//! 审计存储（WP-09，architecture §6.5、api-contract §4.10）：追加写 JSONL + fsync、内存索引、id 递增；
//! 查询过滤/游标分页/排序；保留期清理原子重写；事件构造器与 detail 脱敏兜底。
//!
//! 写顺序：`append` 在持 `tokio::sync::Mutex<Inner>` 时组装事件（脱敏）→ 单行 JSON + `\n` → 常驻
//! append 文件 `write_all + flush + sync_data` → **成功后才** push 内存并 `next_id += 1`；失败返回
//! `AuditError::Write` 不推进 id/不入内存，调用方必须 `?` 并在构造 2xx 前完成。

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, SubsecRound, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::logging::redact_sensitive;
use crate::util::atomic_file::atomic_write;

/// 审计查询默认 limit。
pub const AUDIT_LIMIT_DEFAULT: usize = 100;
/// 审计查询最大 limit。
pub const AUDIT_LIMIT_MAX: usize = 500;

/// 固定审计 action 码（api-contract §4.10）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuditAction {
    /// `auth.login.success`
    AuthLoginSuccess,
    /// `auth.login.failure`
    AuthLoginFailure,
    /// `auth.login.blocked`
    AuthLoginBlocked,
    /// `auth.logout`
    AuthLogout,
    /// `config.update`
    ConfigUpdate,
    /// `instance.create`
    InstanceCreate,
    /// `instance.update`
    InstanceUpdate,
    /// `instance.delete`
    InstanceDelete,
    /// `instance.start`
    InstanceStart,
    /// `instance.stop`
    InstanceStop,
    /// `instance.token.rotate`
    InstanceTokenRotate,
    /// `bans.reload`
    BansReload,
}

impl AuditAction {
    /// 全部固定 action（供查询校验/文档）。
    pub const ALL: [AuditAction; 12] = [
        AuditAction::AuthLoginSuccess,
        AuditAction::AuthLoginFailure,
        AuditAction::AuthLoginBlocked,
        AuditAction::AuthLogout,
        AuditAction::ConfigUpdate,
        AuditAction::InstanceCreate,
        AuditAction::InstanceUpdate,
        AuditAction::InstanceDelete,
        AuditAction::InstanceStart,
        AuditAction::InstanceStop,
        AuditAction::InstanceTokenRotate,
        AuditAction::BansReload,
    ];

    /// 契约字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            AuditAction::AuthLoginSuccess => "auth.login.success",
            AuditAction::AuthLoginFailure => "auth.login.failure",
            AuditAction::AuthLoginBlocked => "auth.login.blocked",
            AuditAction::AuthLogout => "auth.logout",
            AuditAction::ConfigUpdate => "config.update",
            AuditAction::InstanceCreate => "instance.create",
            AuditAction::InstanceUpdate => "instance.update",
            AuditAction::InstanceDelete => "instance.delete",
            AuditAction::InstanceStart => "instance.start",
            AuditAction::InstanceStop => "instance.stop",
            AuditAction::InstanceTokenRotate => "instance.token.rotate",
            AuditAction::BansReload => "bans.reload",
        }
    }

    /// 精确解析（未知 action → None，查询应返回 422 field=action）。
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.as_str() == value)
    }
}

/// 审计结果枚举。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditResult {
    /// 成功。
    Success,
    /// 业务失败。
    Failure,
    /// 被拒绝（如锁定登录）。
    Denied,
}

impl AuditResult {
    /// 小写契约字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            AuditResult::Success => "success",
            AuditResult::Failure => "failure",
            AuditResult::Denied => "denied",
        }
    }

    /// 精确解析；其他值 → None（查询 422 field=result）。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(AuditResult::Success),
            "failure" => Some(AuditResult::Failure),
            "denied" => Some(AuditResult::Denied),
            _ => None,
        }
    }
}

/// 审计事件（响应 `items[]` 外形）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    /// 单调递增事件 ID（从 1 起；重启后 max(id)+1 续接）。
    pub id: u64,
    /// 事件时刻（UTC；JSON 毫秒 Z）。
    #[serde(with = "httpx_types::time::rfc3339_millis")]
    pub ts: DateTime<Utc>,
    /// 操作者（提交用户名/`admin`/`system`）。
    pub actor: String,
    /// 来源 IP 或 `"system"`。
    pub source_ip: String,
    /// 固定 action 码。
    pub action: String,
    /// 目标（`auth`/`bans`/`config`/`instance:<id>`）。
    pub target: String,
    /// 结果。
    pub result: AuditResult,
    /// 已脱敏的结构化 detail。
    pub detail: Value,
}

/// 待写入审计草稿（由调用方在业务动作成功后构造；`append` 会再次脱敏 detail）。
#[derive(Clone, Debug)]
pub struct AuditDraft {
    /// 操作者。
    pub actor: String,
    /// 来源 IP / system。
    pub source_ip: String,
    /// 固定 action。
    pub action: AuditAction,
    /// 目标。
    pub target: String,
    /// 结果。
    pub result: AuditResult,
    /// 结构化 detail（禁止放秘密；append 仍做防御性脱敏）。
    pub detail: Value,
}

impl AuditDraft {
    /// 构造草稿。
    pub fn new(
        actor: impl Into<String>,
        source_ip: impl Into<String>,
        action: AuditAction,
        target: impl Into<String>,
        result: AuditResult,
        detail: Value,
    ) -> Self {
        Self {
            actor: actor.into(),
            source_ip: source_ip.into(),
            action,
            target: target.into(),
            result,
            detail,
        }
    }

    /// 认证事件便捷构造器。
    pub fn auth(
        actor: impl Into<String>,
        source_ip: impl Into<String>,
        action: AuditAction,
        result: AuditResult,
        detail: Value,
    ) -> Self {
        Self::new(actor, source_ip, action, "auth", result, detail)
    }
}

fn is_sensitive_detail_key(key: &str) -> bool {
    // 规范化：小写并去掉 '-'/'_'，覆盖 csrfToken / x-csrf-token / X-CSRF-Token、access_token、
    // refresh_token、session_token、tunnel_token 等所有常见拼写变体。
    let normalized: String = key
        .chars()
        .filter(|character| *character != '-' && *character != '_')
        .flat_map(char::to_lowercase)
        .collect();
    normalized == "password"
        || normalized == "passwd"
        || normalized == "token"
        || normalized.ends_with("token")
        || normalized.ends_with("password")
        || normalized.ends_with("secret")
        || normalized == "session"
        || normalized == "sessionid"
        || normalized == "cookie"
        || normalized == "setcookie"
        || normalized == "authorization"
        || normalized == "proxyauthorization"
        || normalized.contains("privatekey")
}

fn sanitize_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_sensitive_detail_key(key) {
                    // 契约允许非秘密语义占位值 "changed"（如 instance.update 的
                    // tunnelToken:"changed"）；其它任何值一律替换为 "***"，绝不落明文/可逆掩码。
                    if item.as_str() != Some("changed") {
                        *item = Value::String("***".to_owned());
                    }
                } else {
                    sanitize_value(item);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                sanitize_value(item);
            }
        }
        Value::String(text) => {
            let redacted = redact_sensitive(text);
            if redacted != *text {
                *text = redacted;
            }
        }
        _ => {}
    }
}

/// 对 detail 做递归脱敏：敏感键值替换 `***`，普通字符串再过 `redact_sensitive` 兜底；
/// `tlsKeyFile`/`tlsCertFile` 路径保留（契约允许）。返回脱敏后的 detail。
pub fn sanitize_detail(mut detail: Value) -> Value {
    sanitize_value(&mut detail);
    detail
}

/// 审计存储错误（消息不含事件内容/秘密）。
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    /// 读取/建库/文件打开失败。
    #[error("审计存储文件错误: {0}")]
    File(String),
    /// 已有 JSONL 内容不合法。
    #[error("审计文件解析失败: {0}")]
    Parse(String),
    /// 追加/重写写盘失败。
    #[error("审计写入失败: {0}")]
    Write(String),
}

/// 审计查询条件（强类型；可用 [`AuditQuery::from_pairs`] 从查询参数构造）。
#[derive(Clone, Debug, Default)]
pub struct AuditQuery {
    /// limit（None 默认 100；必须 1..=500）。
    pub limit: Option<usize>,
    /// 上一页 `nextCursor`（base64url 编码的事件 id）。
    pub cursor: Option<String>,
    /// 精确 action 过滤。
    pub action: Option<AuditAction>,
    /// 结果过滤。
    pub result: Option<AuditResult>,
    /// 大小写不敏感子串：actor/target/action/detail JSON 文本。
    pub q: Option<String>,
    /// 起始时间（闭区间）。
    pub from: Option<DateTime<Utc>>,
    /// 结束时间（闭区间）。
    pub to: Option<DateTime<Utc>>,
}

impl AuditQuery {
    /// 从查询参数键值对解析（未知键忽略；重复键后者覆盖）。错误带字段名供 422：
    /// limit/cursor/action/result/from/to。
    pub fn from_pairs(pairs: &[(String, String)]) -> Result<Self, AuditQueryError> {
        let mut query = Self::default();
        for (key, value) in pairs {
            match key.as_str() {
                "limit" => {
                    let limit: usize = value.parse().map_err(|_| AuditQueryError::InvalidLimit)?;
                    if !(1..=AUDIT_LIMIT_MAX).contains(&limit) {
                        return Err(AuditQueryError::InvalidLimit);
                    }
                    query.limit = Some(limit);
                }
                "cursor" => query.cursor = Some(value.clone()),
                "action" => {
                    query.action =
                        Some(AuditAction::parse(value).ok_or(AuditQueryError::UnknownAction)?);
                }
                "result" => {
                    query.result =
                        Some(AuditResult::parse(value).ok_or(AuditQueryError::InvalidResult)?);
                }
                "q" => query.q = Some(value.clone()),
                "from" => {
                    query.from = Some(
                        httpx_types::time::parse_rfc3339(value)
                            .map_err(|_| AuditQueryError::InvalidTime("from"))?,
                    );
                }
                "to" => {
                    query.to = Some(
                        httpx_types::time::parse_rfc3339(value)
                            .map_err(|_| AuditQueryError::InvalidTime("to"))?,
                    );
                }
                _ => {}
            }
        }
        Ok(query)
    }
}

/// 审计查询参数错误（`field()` 映射 422 details[].field）。
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuditQueryError {
    /// limit 非法（非整数或越界）。
    #[error("limit 必须在 1–500 之间")]
    InvalidLimit,
    /// cursor 非法/找不到对应事件。
    #[error("无效的 cursor")]
    InvalidCursor,
    /// 未知 action。
    #[error("未知 action")]
    UnknownAction,
    /// 非枚举 result。
    #[error("result 必须是 success|failure|denied")]
    InvalidResult,
    /// from/to 时间格式非法。
    #[error("时间参数不是合法 RFC3339")]
    InvalidTime(&'static str),
}

impl AuditQueryError {
    /// 出错查询参数字段名。
    pub const fn field(&self) -> &'static str {
        match self {
            AuditQueryError::InvalidLimit => "limit",
            AuditQueryError::InvalidCursor => "cursor",
            AuditQueryError::UnknownAction => "action",
            AuditQueryError::InvalidResult => "result",
            AuditQueryError::InvalidTime(field) => field,
        }
    }
}

/// 审计查询结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditQueryResult {
    /// 当前页事件（`(ts,id)` 倒序）。
    pub items: Vec<AuditEvent>,
    /// 下一页游标（base64url；None 表示无更多）。
    pub next_cursor: Option<String>,
}

struct Inner {
    /// 最近一次打开/cleanup 重开后的追加文件句柄；None 表示句柄缺失/重开失败，下一次 append 或
    /// cleanup 会按当前路径重新打开（绝不静默写入跨 rename 的旧句柄）。
    file: Option<File>,
    events: Vec<AuditEvent>,
    next_id: u64,
    #[cfg(test)]
    fail_next_write: bool,
    #[cfg(test)]
    fail_next_reopen: bool,
}

fn open_append(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// 审计存储句柄（克隆共享同一内存索引与常驻文件；所有变更经 tokio Mutex 串行化）。
#[derive(Clone)]
pub struct AuditStore {
    inner: Arc<Mutex<Inner>>,
    path: Arc<PathBuf>,
}

impl AuditStore {
    /// 打开（或创建）`audit.jsonl`：加载已有事件，`next_id = max(id)+1`（空则 1），打开常驻 append
    /// 文件；目录不存在则创建。已有非空行解析失败返回 `AuditError::Parse`（不静默丢事件）。
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, AuditError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|error| AuditError::File(format!("{}: {error}", parent.display())))?;
            }
        }
        let mut events = Vec::new();
        if path.exists() {
            let mut text = String::new();
            File::open(&path)
                .and_then(|mut file| file.read_to_string(&mut text))
                .map_err(|error| AuditError::File(format!("{}: {error}", path.display())))?;
            for (index, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let event: AuditEvent = serde_json::from_str(line)
                    .map_err(|error| AuditError::Parse(format!("第 {} 行: {error}", index + 1)))?;
                events.push(event);
            }
        }
        let next_id = events.iter().map(|event| event.id).max().unwrap_or(0) + 1;
        let file = open_append(&path)
            .map_err(|error| AuditError::File(format!("{}: {error}", path.display())))?;
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                file: Some(file),
                events,
                next_id,
                #[cfg(test)]
                fail_next_write: false,
                #[cfg(test)]
                fail_next_reopen: false,
            })),
            path: Arc::new(path),
        })
    }

    /// 追加事件：对 detail 脱敏 → 分配 `id=next_id`、`ts=now` → 单行 JSON + `\n` → write_all +
    /// flush + sync_data；**成功后才** push 内存并推进 `next_id`。失败返回 `AuditError::Write`，
    /// id 不推进、事件不入内存。
    pub async fn append(&self, draft: AuditDraft) -> Result<AuditEvent, AuditError> {
        let mut inner = self.inner.lock().await;
        let event = AuditEvent {
            id: inner.next_id,
            // 存储/查询统一毫秒精度（与 JSON/JSONL 输出的 UTC RFC3339 毫秒一致）：`from`/`to` 可直接
            // 用响应中的 `ts` 原文做闭区间回查，边界值精确命中（不因内部亚毫秒余数被排除）。
            ts: Utc::now().trunc_subsecs(3),
            actor: redact_sensitive(&draft.actor),
            source_ip: draft.source_ip,
            action: draft.action.as_str().to_owned(),
            target: redact_sensitive(&draft.target),
            result: draft.result,
            detail: sanitize_detail(draft.detail),
        };
        let mut line = serde_json::to_string(&event)
            .map_err(|error| AuditError::Write(format!("序列化失败: {error}")))?;
        line.push('\n');
        #[cfg(test)]
        if inner.fail_next_write {
            inner.fail_next_write = false;
            return Err(AuditError::Write("注入的写失败".to_owned()));
        }
        if inner.file.is_none() {
            let file = open_append(&self.path)
                .map_err(|error| AuditError::File(format!("重新打开审计文件失败: {error}")))?;
            inner.file = Some(file);
        }
        let Some(file) = inner.file.as_mut() else {
            return Err(AuditError::File("审计文件句柄不可用".to_owned()));
        };
        file.write_all(line.as_bytes())
            .and_then(|()| file.flush())
            .and_then(|()| file.sync_data())
            .map_err(|error| AuditError::Write(error.to_string()))?;
        inner.events.push(event.clone());
        inner.next_id += 1;
        Ok(event)
    }

    /// 查询：按 `(ts,id)` 倒序；过滤 action/result/q/from/to；不透明游标 base64url(id) 翻页不重不漏；
    /// limit 默认 100、1..=500；cursor 必须对应内存中仍存在的事件，否则 `InvalidCursor`。
    pub async fn query(&self, query: &AuditQuery) -> Result<AuditQueryResult, AuditQueryError> {
        let limit = query.limit.unwrap_or(AUDIT_LIMIT_DEFAULT);
        if !(1..=AUDIT_LIMIT_MAX).contains(&limit) {
            return Err(AuditQueryError::InvalidLimit);
        }
        let cursor_id = match query.cursor.as_deref() {
            Some(raw) => Some(decode_cursor(raw)?),
            None => None,
        };
        let inner = self.inner.lock().await;
        let cursor_key = match cursor_id {
            Some(id) => Some(
                inner
                    .events
                    .iter()
                    .find(|event| event.id == id)
                    .map(|event| (event.ts, event.id))
                    .ok_or(AuditQueryError::InvalidCursor)?,
            ),
            None => None,
        };
        let lower_q = query.q.as_ref().map(|value| value.to_lowercase());
        let mut matches: Vec<&AuditEvent> = inner
            .events
            .iter()
            .filter(|event| {
                if let Some(action) = query.action {
                    if event.action != action.as_str() {
                        return false;
                    }
                }
                if let Some(result) = query.result {
                    if event.result != result {
                        return false;
                    }
                }
                if let Some(from) = query.from {
                    if event.ts < from {
                        return false;
                    }
                }
                if let Some(to) = query.to {
                    if event.ts > to {
                        return false;
                    }
                }
                if let Some(key) = cursor_key {
                    if (event.ts, event.id) >= key {
                        return false;
                    }
                }
                if let Some(needle) = &lower_q {
                    let detail = serde_json::to_string(&event.detail).unwrap_or_default();
                    let hit = event.action.to_lowercase().contains(needle)
                        || event.target.to_lowercase().contains(needle)
                        || event.actor.to_lowercase().contains(needle)
                        || detail.to_lowercase().contains(needle);
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .collect();
        matches.sort_by_key(|event| std::cmp::Reverse((event.ts, event.id)));
        let next_cursor = if matches.len() > limit {
            matches.get(limit - 1).map(|event| encode_cursor(event.id))
        } else {
            None
        };
        let items = matches.into_iter().take(limit).cloned().collect();
        Ok(AuditQueryResult { items, next_cursor })
    }

    /// 保留期清理：删除 `ts < now - retention_days*86400` 的事件；先把保留事件序列化为 JSONL 并
    /// 通过 `atomic_write` 原子重写文件；成功后**必须按当前路径重新打开 append 句柄并替换
    /// `inner.file`**（rename 后旧句柄在 Windows 上仍指向已被替换的旧文件，继续写会丢失新事件）。
    /// 重开失败时：磁盘与内存索引均已是 `kept`（保持一致），句柄置 None 并显式返回错误；下一次
    /// append/cleanup 会按当前路径重新打开恢复，绝不静默写旧句柄。`atomic_write` 失败时内存/旧文件
    /// 保持原状；`next_id` 不回收。返回删除数量。
    pub async fn cleanup_retention(
        &self,
        retention_days: u16,
        now: DateTime<Utc>,
    ) -> Result<usize, AuditError> {
        let cutoff = now - Duration::days(i64::from(retention_days.max(1)));
        let mut inner = self.inner.lock().await;
        let total = inner.events.len();
        let kept: Vec<AuditEvent> = inner
            .events
            .iter()
            .filter(|event| event.ts >= cutoff)
            .cloned()
            .collect();
        let removed = total - kept.len();
        if removed == 0 {
            if inner.file.is_none() {
                let file = open_append(&self.path)
                    .map_err(|error| AuditError::File(format!("重新打开审计文件失败: {error}")))?;
                inner.file = Some(file);
            }
            return Ok(0);
        }
        let mut bytes = Vec::new();
        for event in &kept {
            let line = serde_json::to_string(event)
                .map_err(|error| AuditError::Write(format!("序列化失败: {error}")))?;
            bytes.extend_from_slice(line.as_bytes());
            bytes.push(b'\n');
        }
        atomic_write(&self.path, &bytes).map_err(|error| AuditError::Write(error.to_string()))?;
        #[cfg(test)]
        if inner.fail_next_reopen {
            inner.fail_next_reopen = false;
            inner.file = None;
            inner.events = kept;
            return Err(AuditError::File("注入的重开失败".to_owned()));
        }
        match open_append(&self.path) {
            Ok(file) => {
                inner.file = Some(file);
                inner.events = kept;
                Ok(removed)
            }
            Err(error) => {
                // 磁盘已原子重写为 kept：同步内存索引保持一致，丢弃旧句柄；下一次 append/cleanup
                // 会按当前路径重新打开，恢复后可继续写新文件。
                inner.file = None;
                inner.events = kept;
                Err(AuditError::File(format!(
                    "重写后重新打开审计文件失败: {error}"
                )))
            }
        }
    }

    /// 内存中事件数量（测试/诊断）。
    pub async fn len(&self) -> usize {
        self.inner.lock().await.events.len()
    }

    /// 内存中事件是否为空。
    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }

    /// 下一个将分配的事件 id。
    pub async fn next_id(&self) -> u64 {
        self.inner.lock().await.next_id
    }

    /// 审计文件路径。
    pub fn path(&self) -> &Path {
        self.path.as_path()
    }

    /// 仅测试：让下一次 `append` 在写盘前失败（验证错误传播/id 不推进/内存不 push）。
    #[cfg(test)]
    pub(crate) async fn inject_next_write_failure(&self) {
        self.inner.lock().await.fail_next_write = true;
    }

    /// 仅测试：模拟 atomic_write 成功后重开文件失败（验证显式错误、内存/磁盘一致、下轮重开恢复）。
    #[cfg(test)]
    pub(crate) async fn inject_next_reopen_failure(&self) {
        self.inner.lock().await.fail_next_reopen = true;
    }
}

fn encode_cursor(id: u64) -> String {
    URL_SAFE_NO_PAD.encode(id.to_string())
}

fn decode_cursor(raw: &str) -> Result<u64, AuditQueryError> {
    if raw.is_empty() {
        return Err(AuditQueryError::InvalidCursor);
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(raw.as_bytes())
        .map_err(|_| AuditQueryError::InvalidCursor)?;
    let text = String::from_utf8(bytes).map_err(|_| AuditQueryError::InvalidCursor)?;
    text.parse::<u64>()
        .map_err(|_| AuditQueryError::InvalidCursor)
}

/// 审计 `detail` 的 `HashMap` 辅助别名（保留给调用方构造 detail）。
pub type AuditDetail = HashMap<String, Value>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_audit_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-audit-{label}-{nanos}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        dir.join("audit.jsonl")
    }

    fn draft(action: AuditAction, actor: &str, detail: Value) -> AuditDraft {
        AuditDraft::new(
            actor,
            "127.0.0.1",
            action,
            "auth",
            AuditResult::Success,
            detail,
        )
    }

    #[tokio::test]
    async fn append_persists_ids_loads_restart_and_continues_sequence() {
        let path = temp_audit_path("restart");
        let store = AuditStore::open(&path).expect("open new audit store");
        assert_eq!(store.next_id().await, 1);
        let first = store
            .append(draft(
                AuditAction::AuthLoginSuccess,
                "admin",
                json!({"username":"admin"}),
            ))
            .await
            .expect("append 1");
        let second = store
            .append(draft(AuditAction::AuthLogout, "admin", json!({})))
            .await
            .expect("append 2");
        assert_eq!((first.id, second.id), (1, 2));
        assert_eq!(store.next_id().await, 3);
        let text = fs::read_to_string(&path).expect("read file");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let value: Value = serde_json::from_str(lines[0]).expect("JSONL");
        assert_eq!(value["id"], 1);
        assert_eq!(value["action"], "auth.login.success");
        assert_eq!(value["sourceIp"], "127.0.0.1");
        assert!(value["ts"].as_str().is_some_and(|ts| ts.ends_with('Z')));

        drop(store);
        let reopened = AuditStore::open(&path).expect("reopen");
        assert_eq!(reopened.next_id().await, 3);
        assert_eq!(reopened.len().await, 2);
        let third = reopened
            .append(draft(
                AuditAction::AuthLoginFailure,
                "admin",
                json!({"failedCount":1}),
            ))
            .await
            .expect("append after restart");
        assert_eq!(third.id, 3);
        assert_eq!(reopened.next_id().await, 4);
        let reopened_again = AuditStore::open(&path).expect("reopen again");
        assert_eq!(reopened_again.len().await, 3);
        assert_eq!(reopened_again.next_id().await, 4);
    }

    #[tokio::test]
    async fn query_filters_sorts_paginates_and_validates_parameters() {
        let path = temp_audit_path("query");
        let store = AuditStore::open(&path).expect("open");
        let actions = [
            AuditAction::AuthLoginSuccess,
            AuditAction::AuthLoginFailure,
            AuditAction::AuthLoginBlocked,
            AuditAction::AuthLogout,
            AuditAction::BansReload,
        ];
        for (index, action) in actions.into_iter().enumerate() {
            let result = match index {
                1 => AuditResult::Failure,
                2 => AuditResult::Denied,
                _ => AuditResult::Success,
            };
            store
                .append(AuditDraft::new(
                    if index == 4 { "system" } else { "admin" },
                    if index == 4 { "system" } else { "127.0.0.1" },
                    action,
                    if index == 4 { "bans" } else { "auth" },
                    result,
                    json!({"note": format!("marker-{index}"), "username": "admin"}),
                ))
                .await
                .expect("append");
        }
        let all = store.query(&AuditQuery::default()).await.expect("all");
        assert_eq!(all.items.len(), 5);
        assert!(all.next_cursor.is_none());
        assert!(all
            .items
            .windows(2)
            .all(|pair| (pair[0].ts, pair[0].id) > (pair[1].ts, pair[1].id)));
        assert_eq!(all.items.first().expect("latest").id, 5);

        let failures = store
            .query(&AuditQuery {
                result: Some(AuditResult::Failure),
                ..AuditQuery::default()
            })
            .await
            .expect("result filter");
        assert_eq!(failures.items.len(), 1);
        assert_eq!(failures.items[0].action, "auth.login.failure");
        let denied = store
            .query(&AuditQuery {
                result: Some(AuditResult::Denied),
                ..AuditQuery::default()
            })
            .await
            .expect("denied");
        assert_eq!(denied.items.len(), 1);
        let action = store
            .query(&AuditQuery {
                action: Some(AuditAction::AuthLogout),
                ..AuditQuery::default()
            })
            .await
            .expect("action");
        assert_eq!(action.items.len(), 1);
        let q_target = store
            .query(&AuditQuery {
                q: Some("SYSTEM".to_owned()),
                ..AuditQuery::default()
            })
            .await
            .expect("q actor/target");
        assert_eq!(q_target.items.len(), 1);
        assert_eq!(q_target.items[0].action, "bans.reload");
        let q_detail = store
            .query(&AuditQuery {
                q: Some("marker-2".to_owned()),
                ..AuditQuery::default()
            })
            .await
            .expect("q detail");
        assert_eq!(q_detail.items.len(), 1);
        assert_eq!(q_detail.items[0].action, "auth.login.blocked");

        let future = Utc::now() + Duration::days(1);
        let past = Utc::now() - Duration::days(1);
        assert!(store
            .query(&AuditQuery {
                from: Some(future),
                ..AuditQuery::default()
            })
            .await
            .expect("from")
            .items
            .is_empty());
        assert!(store
            .query(&AuditQuery {
                to: Some(past),
                ..AuditQuery::default()
            })
            .await
            .expect("to")
            .items
            .is_empty());

        // 分页 limit=2，游标翻页不重不漏。
        let mut cursor = None;
        let mut ids = Vec::new();
        loop {
            let page = store
                .query(&AuditQuery {
                    limit: Some(2),
                    cursor: cursor.clone(),
                    ..AuditQuery::default()
                })
                .await
                .expect("page");
            ids.extend(page.items.iter().map(|event| event.id));
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(ids, vec![5, 4, 3, 2, 1]);

        // 过滤 + 游标。
        let page1 = store
            .query(&AuditQuery {
                limit: Some(1),
                result: Some(AuditResult::Success),
                ..AuditQuery::default()
            })
            .await
            .expect("filtered page");
        assert_eq!(page1.items.len(), 1);
        assert!(page1.next_cursor.is_some());
        let page2 = store
            .query(&AuditQuery {
                limit: Some(1),
                result: Some(AuditResult::Success),
                cursor: page1.next_cursor.clone(),
                ..AuditQuery::default()
            })
            .await
            .expect("filtered page2");
        assert_eq!(page2.items.len(), 1);
        assert_ne!(page1.items[0].id, page2.items[0].id);

        for bad_limit in [Some(0), Some(501)] {
            let error = store
                .query(&AuditQuery {
                    limit: bad_limit,
                    ..AuditQuery::default()
                })
                .await
                .expect_err("invalid limit");
            assert_eq!(error, AuditQueryError::InvalidLimit);
            assert_eq!(error.field(), "limit");
        }
        for bad_cursor in [
            "",
            "!!!not-base64",
            &URL_SAFE_NO_PAD.encode("abc"),
            &URL_SAFE_NO_PAD.encode("999"),
        ] {
            let error = store
                .query(&AuditQuery {
                    cursor: Some(bad_cursor.to_owned()),
                    ..AuditQuery::default()
                })
                .await
                .expect_err("invalid cursor");
            assert_eq!(error, AuditQueryError::InvalidCursor);
            assert_eq!(error.field(), "cursor");
        }

        let pairs: Vec<(String, String)> = [
            ("limit", "2"),
            ("action", "auth.login.success"),
            ("result", "success"),
            ("q", "Admin"),
            ("from", "2020-01-01T00:00:00Z"),
            ("to", "2030-01-01T00:00:00Z"),
            ("unknown", "ignored"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let parsed = AuditQuery::from_pairs(&pairs).expect("parse query pairs");
        assert_eq!(parsed.limit, Some(2));
        assert_eq!(parsed.action, Some(AuditAction::AuthLoginSuccess));
        assert_eq!(parsed.result, Some(AuditResult::Success));
        for (key, value, expected) in [
            ("limit", "0", AuditQueryError::InvalidLimit),
            ("limit", "abc", AuditQueryError::InvalidLimit),
            ("action", "auth.bogus", AuditQueryError::UnknownAction),
            ("result", "ok", AuditQueryError::InvalidResult),
            ("from", "not-time", AuditQueryError::InvalidTime("from")),
            ("to", "not-time", AuditQueryError::InvalidTime("to")),
        ] {
            let pairs = vec![(key.to_owned(), value.to_owned())];
            let error = AuditQuery::from_pairs(&pairs).expect_err("invalid query param");
            assert_eq!(error, expected);
            assert_eq!(error.field(), key);
        }
    }

    #[tokio::test]
    async fn retention_cleanup_rewrites_file_atomically_and_keeps_new_events() {
        let path = temp_audit_path("retention");
        let now = Utc::now();
        let old = now - Duration::days(10);
        let store = AuditStore::open(&path).expect("open");
        // 直接写一条旧事件与一条当前事件后再打开，模拟启动加载历史。
        let old_event = AuditEvent {
            id: 1,
            ts: old,
            actor: "admin".to_owned(),
            source_ip: "127.0.0.1".to_owned(),
            action: "auth.login.success".to_owned(),
            target: "auth".to_owned(),
            result: AuditResult::Success,
            detail: json!({}),
        };
        let new_event = AuditEvent {
            id: 2,
            ts: now,
            actor: "admin".to_owned(),
            source_ip: "127.0.0.1".to_owned(),
            action: "auth.logout".to_owned(),
            target: "auth".to_owned(),
            result: AuditResult::Success,
            detail: json!({}),
        };
        drop(store);
        fs::write(
            &path,
            format!(
                "{}\n{}\n",
                serde_json::to_string(&old_event).expect("old"),
                serde_json::to_string(&new_event).expect("new")
            ),
        )
        .expect("seed file");
        let store = AuditStore::open(&path).expect("reopen seeded");
        assert_eq!(store.next_id().await, 3);
        assert_eq!(
            store.cleanup_retention(90, now).await.expect("no expiry"),
            0
        );
        assert_eq!(store.len().await, 2);
        let removed = store.cleanup_retention(7, now).await.expect("cleanup");
        assert_eq!(removed, 1);
        assert_eq!(store.len().await, 1);
        let remaining = store.query(&AuditQuery::default()).await.expect("query");
        assert_eq!(remaining.items.len(), 1);
        assert_eq!(remaining.items[0].id, 2);
        let file_text = fs::read_to_string(&path).expect("rewritten file");
        assert_eq!(file_text.lines().count(), 1);
        assert!(file_text.contains("\"id\":2"));
        assert!(!file_text.contains("\"id\":1"));
        assert_eq!(
            store.next_id().await,
            3,
            "ids are never reused after retention cleanup"
        );
        let appended = store
            .append(draft(AuditAction::AuthLogout, "admin", json!({})))
            .await
            .expect("append after cleanup");
        assert_eq!(appended.id, 3);
    }

    #[tokio::test]
    async fn cleanup_reopens_file_handle_so_appends_persist_across_rounds_and_restart() {
        let path = temp_audit_path("reopen");
        let store = AuditStore::open(&path).expect("open");
        let first = store
            .append(draft(AuditAction::AuthLoginSuccess, "admin", json!({})))
            .await
            .expect("first append");
        assert_eq!(first.id, 1);
        let future_1 = Utc::now() + Duration::days(2);
        assert_eq!(
            store
                .cleanup_retention(1, future_1)
                .await
                .expect("cleanup round 1"),
            1
        );
        let second = store
            .append(draft(AuditAction::AuthLogout, "admin", json!({})))
            .await
            .expect("append after cleanup");
        assert_eq!(second.id, 2);
        let disk = fs::read_to_string(&path).expect("read disk after cleanup+append");
        assert!(
            disk.contains("\"id\":2"),
            "post-cleanup append must reach the current audit.jsonl (new handle): {disk}"
        );
        assert!(
            !disk.contains("\"id\":1"),
            "expired event was removed: {disk}"
        );
        drop(store);

        let reopened = AuditStore::open(&path).expect("reopen after cleanup+append");
        assert_eq!(
            reopened.next_id().await,
            3,
            "next_id continues after restart"
        );
        let items = reopened
            .query(&AuditQuery::default())
            .await
            .expect("query reopened");
        assert_eq!(
            items.items.iter().map(|event| event.id).collect::<Vec<_>>(),
            vec![2]
        );
        let third = reopened
            .append(draft(
                AuditAction::AuthLoginFailure,
                "admin",
                json!({"failedCount":1}),
            ))
            .await
            .expect("append 3");
        assert_eq!(third.id, 3);

        // 第二轮 cleanup + append：再次验证新句柄。
        let future_2 = future_1 + Duration::days(2);
        assert_eq!(
            reopened
                .cleanup_retention(1, future_2)
                .await
                .expect("cleanup round 2"),
            2
        );
        let fourth = reopened
            .append(draft(
                AuditAction::AuthLoginBlocked,
                "admin",
                json!({"failedCount":5}),
            ))
            .await
            .expect("append 4");
        assert_eq!(fourth.id, 4);
        let disk = fs::read_to_string(&path).expect("read disk after round 2");
        assert!(
            disk.contains("\"id\":4"),
            "second cleanup+append reached disk: {disk}"
        );
        assert!(!disk.contains("\"id\":3") && !disk.contains("\"id\":2"));
        drop(reopened);

        let reopened_again = AuditStore::open(&path).expect("reopen after round 2");
        assert_eq!(reopened_again.next_id().await, 5);
        let items = reopened_again
            .query(&AuditQuery::default())
            .await
            .expect("query after round 2");
        assert_eq!(
            items.items.iter().map(|event| event.id).collect::<Vec<_>>(),
            vec![4]
        );
        let fifth = reopened_again
            .append(draft(AuditAction::AuthLogout, "admin", json!({})))
            .await
            .expect("append 5");
        assert_eq!(fifth.id, 5);
        let disk = fs::read_to_string(&path).expect("read disk final");
        assert!(
            disk.contains("\"id\":5"),
            "append after second restart persisted: {disk}"
        );
    }

    #[tokio::test]
    async fn cleanup_reopen_failure_is_explicit_keeps_state_consistent_and_recovers_next_append() {
        let path = temp_audit_path("reopen-failure");
        let store = AuditStore::open(&path).expect("open");
        let first = store
            .append(draft(AuditAction::AuthLoginSuccess, "admin", json!({})))
            .await
            .expect("first append");
        assert_eq!(first.id, 1);
        let future = Utc::now() + Duration::days(2);
        store.inject_next_reopen_failure().await;
        let error = store
            .cleanup_retention(1, future)
            .await
            .expect_err("injected reopen failure must be returned explicitly");
        assert!(
            matches!(error, AuditError::File(_)),
            "unexpected error: {error:?}"
        );
        assert_eq!(
            store.len().await,
            0,
            "memory kept-set matches rewritten disk"
        );
        assert_eq!(
            store.next_id().await,
            2,
            "failed reopen must not recycle ids"
        );
        let disk = fs::read_to_string(&path).expect("read disk after failed reopen");
        assert!(
            disk.is_empty(),
            "atomic rewrite already persisted kept(empty) set: {disk}"
        );

        // 下一轮 append 按当前路径重新打开并写入，不静默写旧句柄。
        let second = store
            .append(draft(AuditAction::AuthLogout, "admin", json!({})))
            .await
            .expect("append after reopen failure recovers");
        assert_eq!(second.id, 2);
        let disk = fs::read_to_string(&path).expect("read disk after recovery append");
        assert!(
            disk.contains("\"id\":2"),
            "recovered append reached disk: {disk}"
        );
        drop(store);
        let reopened = AuditStore::open(&path).expect("reopen after recovery");
        assert_eq!(reopened.next_id().await, 3);
        let items = reopened
            .query(&AuditQuery::default())
            .await
            .expect("query")
            .items;
        assert_eq!(
            items.iter().map(|event| event.id).collect::<Vec<_>>(),
            vec![2]
        );
    }

    #[tokio::test]
    async fn write_failure_propagates_without_advancing_id_or_pushing_memory() {
        let path = temp_audit_path("failure");
        let store = AuditStore::open(&path).expect("open");
        let first = store
            .append(draft(AuditAction::AuthLoginSuccess, "admin", json!({})))
            .await
            .expect("first");
        assert_eq!(first.id, 1);
        store.inject_next_write_failure().await;
        let error = store
            .append(draft(
                AuditAction::AuthLoginFailure,
                "admin",
                json!({"failedCount":1}),
            ))
            .await
            .expect_err("injected write failure");
        assert!(matches!(error, AuditError::Write(_)));
        assert_eq!(store.len().await, 1, "failed append must not push memory");
        assert_eq!(
            store.next_id().await,
            2,
            "failed append must not advance id"
        );
        assert_eq!(fs::read_to_string(&path).expect("file").lines().count(), 1);
        let retry = store
            .append(draft(
                AuditAction::AuthLoginFailure,
                "admin",
                json!({"failedCount":1}),
            ))
            .await
            .expect("retry");
        assert_eq!(retry.id, 2);
        assert_eq!(store.len().await, 2);
        assert_eq!(store.next_id().await, 3);
    }

    #[tokio::test]
    async fn detail_sanitization_redacts_secrets_and_keeps_allowed_paths() {
        let path = temp_audit_path("sanitize");
        let store = AuditStore::open(&path).expect("open");
        let event = store.append(AuditDraft::new(
            "admin", "127.0.0.1", AuditAction::InstanceUpdate, "instance:abc", AuditResult::Success,
            json!({
                "password": "SECRET-PASSWORD",
                "tunnelToken": "SECRET-TUNNEL-TOKEN",
                "tunnel_token": "SECRET-TUNNEL-UNDERSCORE",
                "changedToken": "changed",
                "x-csrf-token": "SECRET-XCSRF",
                "X-CSRF-Token": "SECRET-XCSRF-CASE",
                "access_token": "SECRET-ACCESS",
                "accessToken": "SECRET-ACCESS-CAMEL",
                "refresh_token": "SECRET-REFRESH",
                "session_token": "SECRET-SESSION-TOKEN",
                "nested": {"privateKey": "SECRET-KEY", "cookie": "sid=SECRET-COOKIE", "safe": "visible"},
                "tlsKeyFile": "C:\\data\\tls\\server.key",
                "message": "Authorization: Bearer SECRET-BEARER password=SECRET-INLINE",
                "changedFields": ["tunnelToken", "name"]
            }),
        )).await.expect("append");
        let detail = &event.detail;
        assert_eq!(detail["password"], "***");
        assert_eq!(detail["tunnelToken"], "***");
        assert_eq!(detail["tunnel_token"], "***");
        assert_eq!(
            detail["changedToken"], "changed",
            "non-secret changed sentinel for sensitive keys is preserved"
        );
        assert_eq!(detail["x-csrf-token"], "***");
        assert_eq!(detail["X-CSRF-Token"], "***");
        assert_eq!(detail["access_token"], "***");
        assert_eq!(detail["accessToken"], "***");
        assert_eq!(detail["refresh_token"], "***");
        assert_eq!(detail["session_token"], "***");
        assert_eq!(detail["nested"]["privateKey"], "***");
        assert_eq!(detail["nested"]["cookie"], "***");
        assert_eq!(detail["nested"]["safe"], "visible");
        assert_eq!(detail["tlsKeyFile"], "C:\\data\\tls\\server.key");
        assert!(!detail["message"]
            .as_str()
            .unwrap_or("")
            .contains("SECRET-BEARER"));
        assert!(!detail["message"]
            .as_str()
            .unwrap_or("")
            .contains("SECRET-INLINE"));
        assert_eq!(detail["changedFields"][0], "tunnelToken");
        let file_text = fs::read_to_string(&path).expect("file");
        for secret in [
            "SECRET-PASSWORD",
            "SECRET-TUNNEL-TOKEN",
            "SECRET-TUNNEL-UNDERSCORE",
            "SECRET-XCSRF",
            "SECRET-XCSRF-CASE",
            "SECRET-ACCESS",
            "SECRET-ACCESS-CAMEL",
            "SECRET-REFRESH",
            "SECRET-SESSION-TOKEN",
            "SECRET-KEY",
            "SECRET-COOKIE",
            "SECRET-BEARER",
            "SECRET-INLINE",
        ] {
            assert!(
                !file_text.contains(secret),
                "audit file leaked {secret}: {file_text}"
            );
        }
    }

    /// D04：审计查询 `from`/`to` 闭区间；真实 `append` 存储的 ts 截断到响应/JSONL 的毫秒精度，
    /// 用响应里的 ts 原文回填 `[ts, ts]` 必含该事件；相邻毫秒边界（单边/双边/亚毫秒输入）不误含不遗漏。
    #[tokio::test]
    async fn from_to_closed_interval_matches_serialized_millisecond_ts_and_neighbours() {
        let raw = |text: &str| httpx_types::time::parse_rfc3339(text).expect("rfc3339");
        let path = temp_audit_path("closed-interval");
        let store = AuditStore::open(&path).expect("open");
        let mut appended = Vec::new();
        for _ in 0..4 {
            let event = store
                .append(draft(AuditAction::AuthLoginSuccess, "admin", json!({})))
                .await
                .expect("append");
            let value = serde_json::to_value(&event).expect("event json");
            let ts_text = value["ts"].as_str().expect("ts string");
            let boundary = raw(ts_text);
            assert_eq!(
                event.ts, boundary,
                "stored ts must equal the serialized millisecond ts"
            );
            let page = store
                .query(&AuditQuery {
                    from: Some(boundary),
                    to: Some(boundary),
                    limit: Some(500),
                    ..AuditQuery::default()
                })
                .await
                .expect("closed interval query");
            assert!(
                page.items.iter().any(|item| item.id == event.id),
                "event {} must be included in [ts, ts] using its serialized ts {ts_text}",
                event.id
            );
            appended.push(event);
        }
        assert!(appended.windows(2).all(|pair| pair[0].id < pair[1].id));
        drop(store);

        // 相邻毫秒边界：写入 ms 对齐的历史事件后重开，验证闭区间/倒序/游标组合。
        let seeded_path = temp_audit_path("closed-interval-seeded");
        let seed = |id: u64, ts: &str, action: &str| AuditEvent {
            id,
            ts: raw(ts),
            actor: "admin".to_owned(),
            source_ip: "127.0.0.1".to_owned(),
            action: action.to_owned(),
            target: "auth".to_owned(),
            result: AuditResult::Success,
            detail: json!({}),
        };
        let seeded = [
            seed(1, "2026-12-20T12:00:00.123Z", "auth.login.success"),
            seed(2, "2026-12-20T12:00:00.124Z", "auth.logout"),
            seed(3, "2026-12-20T12:00:00.125Z", "auth.login.success"),
        ];
        let content: String = seeded
            .iter()
            .map(|event| format!("{}\n", serde_json::to_string(event).expect("seed json")))
            .collect();
        fs::write(&seeded_path, content).expect("seed audit file");
        let seeded_store = AuditStore::open(&seeded_path).expect("open seeded store");
        async fn ids(
            store: &AuditStore,
            from: Option<DateTime<Utc>>,
            to: Option<DateTime<Utc>>,
        ) -> Vec<u64> {
            store
                .query(&AuditQuery {
                    from,
                    to,
                    limit: Some(500),
                    ..AuditQuery::default()
                })
                .await
                .expect("valid range")
                .items
                .iter()
                .map(|item| item.id)
                .collect()
        }
        let t123 = raw("2026-12-20T12:00:00.123Z");
        let t124 = raw("2026-12-20T12:00:00.124Z");
        let t125 = raw("2026-12-20T12:00:00.125Z");
        // [ts, ts] 精确命中边界（ts 相等包含）。
        assert_eq!(ids(&seeded_store, Some(t123), Some(t123)).await, vec![1]);
        assert_eq!(ids(&seeded_store, Some(t124), Some(t124)).await, vec![2]);
        assert_eq!(ids(&seeded_store, Some(t125), Some(t125)).await, vec![3]);
        // 单边：from 含自身及更新、to 含自身及更旧；倒序保持。
        assert_eq!(ids(&seeded_store, Some(t124), None).await, vec![3, 2]);
        assert_eq!(ids(&seeded_store, None, Some(t124)).await, vec![2, 1]);
        assert_eq!(ids(&seeded_store, Some(t125), None).await, vec![3]);
        assert_eq!(ids(&seeded_store, None, Some(t123)).await, vec![1]);
        // 双边窗口含两端、不含窗口外相邻毫秒。
        assert_eq!(ids(&seeded_store, Some(t124), Some(t125)).await, vec![3, 2]);
        assert_eq!(ids(&seeded_store, Some(t123), Some(t124)).await, vec![2, 1]);
        assert!(
            ids(&seeded_store, Some(t125 + Duration::milliseconds(1)), None)
                .await
                .is_empty()
        );
        assert!(
            ids(&seeded_store, None, Some(t123 - Duration::milliseconds(1)))
                .await
                .is_empty()
        );
        // 亚毫秒输入边界按真实时刻比较（.1245 晚于 .124、早于 .125）。
        let inside = raw("2026-12-20T12:00:00.124500Z");
        assert_eq!(ids(&seeded_store, Some(inside), None).await, vec![3]);
        assert_eq!(ids(&seeded_store, None, Some(inside)).await, vec![2, 1]);

        // limit + cursor 在闭区间过滤下翻页不重不漏。
        let first = seeded_store
            .query(&AuditQuery {
                from: Some(t123),
                to: Some(t125),
                limit: Some(2),
                ..AuditQuery::default()
            })
            .await
            .expect("bounded first page");
        assert_eq!(
            first.items.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![3, 2]
        );
        let cursor = first.next_cursor.expect("more events in window");
        let second = seeded_store
            .query(&AuditQuery {
                from: Some(t123),
                to: Some(t125),
                cursor: Some(cursor),
                limit: Some(2),
                ..AuditQuery::default()
            })
            .await
            .expect("bounded second page");
        assert_eq!(
            second.items.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![1]
        );
        assert!(second.next_cursor.is_none());
    }
}
