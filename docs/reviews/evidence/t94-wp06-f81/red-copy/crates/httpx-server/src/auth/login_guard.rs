//! 登录防护：递增失败计数、60s/600s/永久封禁、原子持久化与 `bans.json` 热加载（architecture §6.4、
//! config.md §5、R-13…R-33）。
//!
//! 内存记录是权威状态；每次计数变化/成功清零先构造新 `BTreeMap` 副本并原子写盘，成功后才提交内存
//! 并对外返回（写盘失败返回 `LoginError`，不推进计数、不宣称成功）。锁定期内任何凭据一律 Blocked，
//! 不计数不延长。`attempt` 持有 `tokio::sync::Mutex<GuardState>`，Argon2 校验在 `spawn_blocking`
//! 内执行，确保并发失败尝试严格串行、计数不丢失（R-33）。watcher 每 250ms 比较原始字节：非法内容
//! 保留旧状态且不覆盖坏文件，相同坏内容不重复告警；修复后自动加载；删除则清空并重建空文件；自身
//! 写入同步更新已见字节/摘要，不会回环产生 reload 审计。

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::audit::{AuditAction, AuditDraft, AuditResult, AuditStore};
use crate::auth::bans_file::{
    canonical_ip, parse_bans, serialize_bans, BanRecord, Clock, SystemClock,
};
use crate::auth::password::verify_admin;
use crate::util::atomic_file::atomic_write;

/// 返回给登录 handler 的判定结果（`attempt` 已确保对应内存/文件状态已提交）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginAttempt {
    /// 凭据正确：该 IP 记录已删除并落盘。
    Success,
    /// 凭据错误：累计 `failed_count`；`triggered` 为 true 表示本次触发（或处于）封禁阈值。
    Failed {
        /// 本次失败后的累计次数。
        failed_count: u32,
        /// 距下一阈值还差几次（15 时为 0）。
        remaining: u32,
        /// 是否本次触发封禁（第 5/10/15 次）。
        triggered: bool,
        /// 触发封禁的档位（`1m`/`10m`/`permanent`）；未触发为 None。
        stage: Option<BanStage>,
        /// 触发后的锁定截止时刻（永久为 None）。
        locked_until: Option<DateTime<Utc>>,
        /// 是否永久封禁（仅 n>=15）。
        permanent: bool,
    },
    /// 锁定期内被拒（正确/错误凭据均不改状态、不校验口令）。
    Blocked {
        /// 当前锁定记录。
        ban: BanRecord,
    },
}

/// 触发封禁的档位（契约 `banStage` 值）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BanStage {
    /// 第 5 次失败：60 秒。
    OneMinute,
    /// 第 10 次失败：600 秒。
    TenMinutes,
    /// 第 15 次失败：永久。
    Permanent,
}

impl BanStage {
    /// 契约字符串 `1m`/`10m`/`permanent`。
    pub const fn as_str(self) -> &'static str {
        match self {
            BanStage::OneMinute => "1m",
            BanStage::TenMinutes => "10m",
            BanStage::Permanent => "permanent",
        }
    }
}

/// 登录防护持久化错误（写盘失败 → handler 500；内存保持旧状态）。
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    /// `bans.json` 原子写盘失败（消息仅路径/IO 原因，不含口令）。
    #[error("bans.json 持久化失败: {0}")]
    Persist(String),
}

/// 内存防护状态（记录 + 最近观察到的原始字节 + 已应用内容摘要）+ 最后加载时刻。
#[derive(Clone, Debug)]
pub struct GuardState {
    /// 内存权威记录（按规范 IP 排序）。
    pub records: BTreeMap<IpAddr, BanRecord>,
    /// 最近一次观察到的文件原始字节（含非法内容，用于去重/失败只报一次）。
    pub last_seen_bytes: Option<Vec<u8>>,
    /// 最近一次成功应用/自身写入内容的 SHA-256。
    pub last_applied_bytes_hash: [u8; 32],
    /// 最近一次成功加载/写入时刻（UTC）。
    pub last_loaded_at: DateTime<Utc>,
    last_read_error: Option<String>,
}

/// `reload_once` 结果（watcher 据此写日志/审计；`Unchanged` 不产生任何日志/审计）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BanReloadOutcome {
    /// 文件内容与已见字节相同或摘要未变，无需处理。
    Unchanged,
    /// 文件被删除：内存清空并重建空合法文件。
    Deleted {
        /// 重建后的记录数（0）。
        record_count: usize,
    },
    /// 外部合法修改已应用。
    Loaded {
        /// 加载后的记录数。
        record_count: usize,
    },
    /// 外部内容非法：保留旧状态、不覆盖坏文件。
    Invalid {
        /// 不含输入内容的原因。
        reason: String,
    },
    /// 读取/重建文件的非 NotFound 错误（保持现状，下轮重试；相同错误去重）。
    ReadError {
        /// IO 原因。
        reason: String,
    },
}

/// `/api/bans` 单条视图（`active`/`stage` 按当前时钟派生）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BanView {
    /// 规范 IP 文本。
    pub ip: String,
    /// 累计失败次数。
    pub failed_count: u32,
    /// 是否永久。
    pub permanent: bool,
    /// 临时封禁截止（UTC 毫秒 Z）；永久/无则 null；到期后保留原值。
    pub banned_until: Option<String>,
    /// 当前是否处于锁定期。
    pub active: bool,
    /// API stage：counting/ban_1m/ban_10m/permanent。
    pub stage: &'static str,
    /// 记录最近更新时刻（UTC 毫秒 Z）。
    pub updated_at: String,
}

/// `/api/bans` 响应外形。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BansSnapshotView {
    /// 按 `failedCount desc, ip asc` 排序的记录。
    pub records: Vec<BanView>,
    /// 最近成功加载/写入时刻（UTC 毫秒 Z）。
    pub last_loaded_at: String,
}

/// 登录防护句柄（克隆共享同一状态；`Arc<LoginGuard>` 用于 AppState/任务）。
pub struct LoginGuard {
    inner: tokio::sync::Mutex<GuardState>,
    clock: Arc<dyn Clock>,
    path: PathBuf,
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn remaining_for(failed_count: u32) -> u32 {
    let threshold: u32 = if failed_count < 5 {
        5
    } else if failed_count < 10 {
        10
    } else {
        15
    };
    threshold.saturating_sub(failed_count)
}

fn persist_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut last_error = String::new();
    // 少量重试覆盖 Windows 杀软/索引器短暂占用；每次均原子写（tmp+sync_all+rename）。
    for attempt in 0..3 {
        match atomic_write(path, bytes) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = error.to_string();
                if attempt < 2 {
                    std::thread::sleep(StdDuration::from_millis(10));
                }
            }
        }
    }
    Err(last_error)
}

impl LoginGuard {
    /// 启动加载 `<dataDir>/bans.json`：
    /// - 不存在 → 原子创建空规范文件，`last_seen_bytes=Some(empty_bytes)`；
    /// - 合法 → 应用记录，`last_seen_bytes=Some(raw)`；
    /// - 非法 → 空记录启动、保留坏文件并返回 warning（后续 watcher 修复后自动加载，不写 reload 审计）；
    /// - 读取/写盘失败 → 返回 warning，以空记录启动（写失败时 watcher 重试）。
    pub async fn load(path: impl Into<PathBuf>, clock: Arc<dyn Clock>) -> (Self, Vec<String>) {
        let path = path.into();
        let now = clock.now();
        let mut warnings = Vec::new();
        let mut records = BTreeMap::new();
        let mut last_seen_bytes: Option<Vec<u8>> = None;
        let mut last_hash = sha256(&[]);
        let mut last_loaded_at = now;
        match std::fs::read(&path) {
            Ok(bytes) => {
                last_seen_bytes = Some(bytes.clone());
                match parse_bans(&bytes) {
                    Ok(parsed) => {
                        last_hash = sha256(&bytes);
                        records = parsed;
                        last_loaded_at = now;
                    }
                    Err(reason) => {
                        warnings.push(format!(
                            "bans.json 非法（{}），以空记录启动并保留坏文件；修复后热加载",
                            reason
                        ));
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let bytes = serialize_bans(&BTreeMap::new(), now);
                match persist_bytes(&path, &bytes) {
                    Ok(()) => {
                        last_hash = sha256(&bytes);
                        last_seen_bytes = Some(bytes);
                        last_loaded_at = now;
                    }
                    Err(reason) => warnings.push(format!("创建空 bans.json 失败: {reason}")),
                }
            }
            Err(error) => warnings.push(format!("读取 bans.json 失败: {error}")),
        }
        (
            Self {
                inner: tokio::sync::Mutex::new(GuardState {
                    records,
                    last_seen_bytes,
                    last_applied_bytes_hash: last_hash,
                    last_loaded_at,
                    last_read_error: None,
                }),
                clock,
                path,
            },
            warnings,
        )
    }

    /// 当前时钟时刻（handler 用于会话 TTL 计算，测试可注入 ManualClock）。
    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// `bans.json` 路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 当前内存记录快照（按 IP 排序）。
    pub async fn records_snapshot(&self) -> Vec<BanRecord> {
        self.inner.lock().await.records.values().cloned().collect()
    }

    /// 当前内存记录数量。
    pub async fn record_count(&self) -> usize {
        self.inner.lock().await.records.len()
    }

    /// 当前处于锁定期的 IP（永久或 `now < bannedUntil`）；供 watcher 在外部热加载后失效其遗留会话。
    pub async fn locked_ips(&self) -> Vec<IpAddr> {
        let state = self.inner.lock().await;
        let now = self.clock.now();
        state
            .records
            .values()
            .filter(|record| record.is_locked(now))
            .map(|record| record.ip)
            .collect()
    }

    /// 登录尝试（单次持锁串行化）：
    /// 1. 已锁定（永久或 `now < bannedUntil`）→ Blocked，不计数不延长、不校验口令；
    /// 2. 否则 `spawn_blocking(verify_admin)`；正确 → 删除该 IP 记录并写盘（即使原本无记录也刷新
    ///    canonical 文件）→ Success；错误 → 累计计数并按 5/10/15 阈值设置封禁/到期时刻，先写盘成功
    ///    再提交内存 → Failed。
    pub async fn attempt(
        &self,
        ip: IpAddr,
        username: &str,
        password: &str,
    ) -> Result<LoginAttempt, LoginError> {
        let ip = canonical_ip(ip);
        let mut state = self.inner.lock().await;
        let now = self.clock.now();
        if let Some(existing) = state.records.get(&ip) {
            if existing.is_locked(now) {
                return Ok(LoginAttempt::Blocked {
                    ban: existing.clone(),
                });
            }
        }
        // 无论用户名是否正确都执行 Argon2 校验；spawn_blocking 避免阻塞异步 worker。持锁等待
        // 保持 attempt 串行（单管理员低 QPS，可接受）。
        let username_owned = username.to_owned();
        let password_owned = password.to_owned();
        let verified =
            tokio::task::spawn_blocking(move || verify_admin(&username_owned, &password_owned))
                .await
                .unwrap_or(false);

        let mut new_records = state.records.clone();
        let outcome = if verified {
            new_records.remove(&ip);
            LoginAttempt::Success
        } else {
            let previous = state
                .records
                .get(&ip)
                .map_or(0, |record| record.failed_count);
            let failed_count = previous.saturating_add(1).min(1_000_000);
            let (permanent, banned_until, triggered, stage) = if failed_count >= 15 {
                (true, None, true, Some(BanStage::Permanent))
            } else if failed_count == 10 {
                (
                    false,
                    Some(now + Duration::seconds(600)),
                    true,
                    Some(BanStage::TenMinutes),
                )
            } else if failed_count == 5 {
                (
                    false,
                    Some(now + Duration::seconds(60)),
                    true,
                    Some(BanStage::OneMinute),
                )
            } else {
                (false, None, false, None)
            };
            new_records.insert(
                ip,
                BanRecord {
                    ip,
                    failed_count,
                    permanent,
                    banned_until,
                    updated_at: now,
                },
            );
            LoginAttempt::Failed {
                failed_count,
                remaining: remaining_for(failed_count),
                triggered,
                stage,
                locked_until: banned_until,
                permanent,
            }
        };
        let bytes = serialize_bans(&new_records, now);
        if let Err(reason) = persist_bytes(&self.path, &bytes) {
            // 写盘失败：不提交内存计数/删除，不更新 last_seen；handler 500。
            return Err(LoginError::Persist(reason));
        }
        state.records = new_records;
        state.last_applied_bytes_hash = sha256(&bytes);
        state.last_seen_bytes = Some(bytes);
        state.last_loaded_at = now;
        state.last_read_error = None;
        Ok(outcome)
    }

    /// 执行一次 `bans.json` 外部变更检查（watcher 每 250ms 调用；单测可直接调用）。
    pub async fn reload_once(&self) -> BanReloadOutcome {
        let mut state = self.inner.lock().await;
        let now = self.clock.now();
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                if state.last_seen_bytes.as_deref() == Some(bytes.as_slice()) {
                    state.last_read_error = None;
                    return BanReloadOutcome::Unchanged;
                }
                // 先记录已见字节：非法内容只告警/审计一次，不重复刷屏。
                state.last_seen_bytes = Some(bytes.clone());
                state.last_read_error = None;
                match parse_bans(&bytes) {
                    Ok(records) => {
                        let hash = sha256(&bytes);
                        if hash != state.last_applied_bytes_hash {
                            let record_count = records.len();
                            state.records = records;
                            state.last_applied_bytes_hash = hash;
                            state.last_loaded_at = now;
                            BanReloadOutcome::Loaded { record_count }
                        } else {
                            BanReloadOutcome::Unchanged
                        }
                    }
                    Err(reason) => BanReloadOutcome::Invalid { reason },
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // 运行中删除：清空内存并重建空合法文件；写失败保留下轮重试。
                state.records.clear();
                let bytes = serialize_bans(&BTreeMap::new(), now);
                match persist_bytes(&self.path, &bytes) {
                    Ok(()) => {
                        state.last_seen_bytes = Some(bytes.clone());
                        state.last_applied_bytes_hash = sha256(&bytes);
                        state.last_loaded_at = now;
                        state.last_read_error = None;
                        BanReloadOutcome::Deleted { record_count: 0 }
                    }
                    Err(reason) => {
                        state.last_seen_bytes = None;
                        let message = format!("重建空 bans.json 失败: {reason}");
                        state.last_read_error = Some(message.clone());
                        BanReloadOutcome::ReadError { reason: message }
                    }
                }
            }
            Err(error) => {
                let reason = error.to_string();
                if state.last_read_error.as_deref() == Some(reason.as_str()) {
                    return BanReloadOutcome::Unchanged;
                }
                state.last_read_error = Some(reason.clone());
                BanReloadOutcome::ReadError { reason }
            }
        }
    }

    /// 生成 `/api/bans` 响应：`active` 按当前时钟计算；`stage` 派生；排序 `failedCount desc, ip asc`；
    /// `lastLoadedAt` 为最近加载/写入时刻（UTC 毫秒 Z）。
    pub async fn snapshot_view(&self) -> BansSnapshotView {
        let state = self.inner.lock().await;
        let now = self.clock.now();
        let mut records: Vec<&BanRecord> = state.records.values().collect();
        records.sort_by(|left, right| {
            right
                .failed_count
                .cmp(&left.failed_count)
                .then_with(|| left.ip.to_string().cmp(&right.ip.to_string()))
        });
        let records = records
            .into_iter()
            .map(|record| {
                let permanent = record.is_permanent();
                BanView {
                    ip: record.ip.to_string(),
                    failed_count: record.failed_count,
                    permanent,
                    banned_until: if permanent {
                        None
                    } else {
                        record
                            .banned_until
                            .map(httpx_types::time::format_rfc3339_millis)
                    },
                    active: record.is_locked(now),
                    stage: record.stage(),
                    updated_at: httpx_types::time::format_rfc3339_millis(record.updated_at),
                }
            })
            .collect();
        BansSnapshotView {
            records,
            last_loaded_at: httpx_types::time::format_rfc3339_millis(state.last_loaded_at),
        }
    }

    /// 仅测试：模拟读取 `bans.json` 返回非 NotFound IO 错误（路径指向目录时自然触发，无需额外注入）。
    #[cfg(test)]
    pub async fn last_loaded_at(&self) -> DateTime<Utc> {
        self.inner.lock().await.last_loaded_at
    }
}

/// 启动 `bans.json` 热加载 watcher：每 250ms 调用 `reload_once`，把 `Loaded`/`Deleted`/`Invalid`
/// 写入审计（actor/sourceIp=`system`、target=`bans`、action=`bans.reload`）并记录结构化日志；
/// `Unchanged` 与相同读错误不重复告警；取消时退出。审计写入失败仅 error 日志，不停止 watcher。
pub fn start_bans_watcher(
    guard: Arc<LoginGuard>,
    audit: AuditStore,
    sessions: crate::auth::session::SessionStore,
    cancel: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(StdDuration::from_millis(250));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = ticker.tick() => {
                    let outcome = guard.reload_once().await;
                    let event: Option<(AuditResult, serde_json::Value)> = match outcome {
                        BanReloadOutcome::Unchanged => None,
                        BanReloadOutcome::Deleted { record_count } => {
                            tracing::info!(record_count, "bans.json 被删除，已清空记录并重建空文件");
                            Some((AuditResult::Success, serde_json::json!({"deleted": true, "recordCount": record_count})))
                        }
                        BanReloadOutcome::Loaded { record_count } => {
                            tracing::info!(record_count, "bans.json 外部修改已热加载生效");
                            // 外部编辑新增/更新的封禁立即失效对应 IP 的遗留会话（≤2s 内与记录生效同步）。
                            for ip in guard.locked_ips().await {
                                sessions.remove_by_ip(ip).await;
                            }
                            Some((AuditResult::Success, serde_json::json!({"recordCount": record_count, "changed": true})))
                        }
                        BanReloadOutcome::Invalid { reason } => {
                            tracing::warn!(%reason, "bans.json 非法，保留最近有效状态且不覆盖坏文件");
                            Some((AuditResult::Failure, serde_json::json!({"reason": reason})))
                        }
                        BanReloadOutcome::ReadError { reason } => {
                            tracing::warn!(%reason, "bans.json 读取失败，保持当前状态并在下轮重试");
                            None
                        }
                    };
                    if let Some((result, detail)) = event {
                        let draft = AuditDraft::new("system", "system", AuditAction::BansReload, "bans", result, detail);
                        if let Err(error) = audit.append(draft).await {
                            tracing::error!(error = %error, "bans.reload 审计写入失败");
                        }
                    }
                }
            }
        }
    })
}

/// 使用系统时钟创建 `Arc<LoginGuard>` 的便捷加载（生产用）。
pub async fn load_with_system_clock(path: impl Into<PathBuf>) -> (Arc<LoginGuard>, Vec<String>) {
    let (guard, warnings) = LoginGuard::load(path, Arc::new(SystemClock)).await;
    (Arc::new(guard), warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::bans_file::ManualClock;
    use chrono::TimeZone;
    use serde_json::json;

    const TEST_PASSWORD: &str = "Liang12123";

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-guard-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn start_time() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .single()
            .expect("timestamp")
    }

    async fn new_guard(label: &str) -> (Arc<LoginGuard>, Arc<ManualClock>, PathBuf) {
        let dir = temp_dir(label);
        let path = dir.join("bans.json");
        let clock = Arc::new(ManualClock::new(start_time()));
        let (guard, warnings) = LoginGuard::load(&path, clock.clone()).await;
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        (Arc::new(guard), clock, dir)
    }

    #[tokio::test]
    async fn escalating_failures_60s_600s_permanent_locks_do_not_count_and_success_clears() {
        let (guard, clock, dir) = new_guard("escalation").await;
        let ip: IpAddr = "127.0.0.1".parse().expect("ip");
        let path = guard.path().to_path_buf();
        let now = start_time();

        for n in 1..=4u32 {
            let outcome = guard.attempt(ip, "admin", "wrong").await.expect("attempt");
            assert_eq!(
                outcome,
                LoginAttempt::Failed {
                    failed_count: n,
                    remaining: 5 - n,
                    triggered: false,
                    stage: None,
                    locked_until: None,
                    permanent: false,
                }
            );
        }
        let fifth = guard.attempt(ip, "admin", "wrong").await.expect("5th");
        assert_eq!(
            fifth,
            LoginAttempt::Failed {
                failed_count: 5,
                remaining: 5,
                triggered: true,
                stage: Some(BanStage::OneMinute),
                locked_until: Some(now + Duration::seconds(60)),
                permanent: false,
            }
        );
        let records = guard.records_snapshot().await;
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].failed_count, 5);
        assert_eq!(records[0].banned_until, Some(now + Duration::seconds(60)));
        assert!(guard.snapshot_view().await.records[0].active);

        // 锁定期内：错误或正确口令都 Blocked；计数/截止不延长；不校验口令。
        clock.advance(Duration::seconds(30));
        for (user, pass) in [("admin", "wrong"), ("admin", TEST_PASSWORD)] {
            let blocked = guard.attempt(ip, user, pass).await.expect("blocked");
            assert!(
                matches!(blocked, LoginAttempt::Blocked { ban } if ban.failed_count == 5 && ban.banned_until == Some(now + Duration::seconds(60)))
            );
        }
        clock.set(now + Duration::seconds(60));
        let view = guard.snapshot_view().await;
        assert!(!view.records[0].active, "exactly bannedUntil is expired");
        assert_eq!(view.records[0].stage, "ban_1m");
        let still_has_old_deadline =
            guard.records_snapshot().await[0].banned_until == Some(now + Duration::seconds(60));
        assert!(
            still_has_old_deadline,
            "expiry does not rewrite file/deadline"
        );

        // 6..=9：401 计数，不锁。
        for n in 6..=9u32 {
            let outcome = guard.attempt(ip, "admin", "wrong").await.expect("attempt");
            assert!(
                matches!(outcome, LoginAttempt::Failed { failed_count, remaining, triggered: false, stage: None, locked_until: None, permanent: false } if failed_count == n && remaining == 10 - n)
            );
            assert_eq!(guard.records_snapshot().await[0].banned_until, None);
        }
        let tenth_start = clock.now();
        let tenth = guard.attempt(ip, "admin", "wrong").await.expect("10th");
        assert_eq!(
            tenth,
            LoginAttempt::Failed {
                failed_count: 10,
                remaining: 5,
                triggered: true,
                stage: Some(BanStage::TenMinutes),
                locked_until: Some(tenth_start + Duration::seconds(600)),
                permanent: false,
            }
        );
        clock.advance(Duration::seconds(300));
        assert!(
            matches!(guard.attempt(ip, "admin", "wrong").await.expect("locked"), LoginAttempt::Blocked { ban } if ban.failed_count == 10 && ban.banned_until == Some(tenth_start + Duration::seconds(600)))
        );
        clock.set(tenth_start + Duration::seconds(600));
        assert!(!guard.snapshot_view().await.records[0].active);
        for n in 11..=14u32 {
            let outcome = guard.attempt(ip, "admin", "wrong").await.expect("attempt");
            assert!(
                matches!(outcome, LoginAttempt::Failed { failed_count, remaining, triggered: false, stage: None, locked_until: None, permanent: false } if failed_count == n && remaining == 15 - n)
            );
        }
        let fifteenth = guard.attempt(ip, "admin", "wrong").await.expect("15th");
        assert_eq!(
            fifteenth,
            LoginAttempt::Failed {
                failed_count: 15,
                remaining: 0,
                triggered: true,
                stage: Some(BanStage::Permanent),
                locked_until: None,
                permanent: true,
            }
        );
        let records = guard.records_snapshot().await;
        assert!(records[0].permanent && records[0].banned_until.is_none());
        clock.advance(Duration::days(10000));
        assert!(
            matches!(guard.attempt(ip, "admin", TEST_PASSWORD).await.expect("permanent blocked"), LoginAttempt::Blocked { ban } if ban.permanent && ban.failed_count == 15)
        );
        let view = guard.snapshot_view().await;
        assert_eq!(view.records[0].stage, "permanent");
        assert!(view.records[0].active);
        assert_eq!(view.records[0].banned_until, None);

        // 另一 IP 成功登录清零；错误后从 1 重新计数。
        let other: IpAddr = "10.0.0.9".parse().expect("ip");
        assert!(matches!(
            guard.attempt(other, "admin", "wrong").await.expect("fail"),
            LoginAttempt::Failed {
                failed_count: 1,
                ..
            }
        ));
        assert!(matches!(
            guard.attempt(other, "admin", "wrong").await.expect("fail"),
            LoginAttempt::Failed {
                failed_count: 2,
                ..
            }
        ));
        assert_eq!(
            guard
                .attempt(other, "admin", TEST_PASSWORD)
                .await
                .expect("success"),
            LoginAttempt::Success
        );
        let view = guard.snapshot_view().await;
        assert_eq!(
            view.records.len(),
            1,
            "successful login removes record for that IP only"
        );
        assert_eq!(view.records[0].ip, "127.0.0.1");
        let disk = std::fs::read_to_string(&path).expect("bans file");
        assert!(disk.contains("\"failedCount\": 15") && disk.contains("\"permanent\": true"));
        assert!(!disk.contains("10.0.0.9"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn successful_login_clears_existing_record_and_persists() {
        let (guard, _clock, dir) = new_guard("clear").await;
        let ip: IpAddr = "192.0.2.5".parse().expect("ip");
        for _ in 0..2 {
            assert!(matches!(
                guard.attempt(ip, "admin", "bad").await.expect("fail"),
                LoginAttempt::Failed { .. }
            ));
        }
        assert_eq!(guard.record_count().await, 1);
        assert_eq!(
            guard
                .attempt(ip, "admin", TEST_PASSWORD)
                .await
                .expect("success"),
            LoginAttempt::Success
        );
        assert_eq!(guard.record_count().await, 0);
        let parsed =
            parse_bans(&std::fs::read(guard.path()).expect("file")).expect("valid persisted file");
        assert!(parsed.is_empty());
        assert!(matches!(
            guard.attempt(ip, "admin", "bad").await.expect("next fail"),
            LoginAttempt::Failed {
                failed_count: 1,
                ..
            }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn concurrent_failed_attempts_are_serialized_atomically_under_single_lock() {
        let (guard, _clock, dir) = new_guard("concurrent").await;
        let ip: IpAddr = "198.51.100.7".parse().expect("ip");
        let mut handles = Vec::new();
        for _ in 0..8 {
            let guard = guard.clone();
            handles.push(tokio::spawn(async move {
                guard.attempt(ip, "admin", "wrong").await.expect("attempt")
            }));
        }
        let mut failed_counts = Vec::new();
        let mut blocked = 0usize;
        for handle in handles {
            match handle.await.expect("join") {
                LoginAttempt::Failed { failed_count, .. } => failed_counts.push(failed_count),
                LoginAttempt::Blocked { ban } => {
                    assert_eq!(ban.failed_count, 5);
                    blocked += 1;
                }
                LoginAttempt::Success => panic!("wrong password cannot succeed"),
            }
        }
        failed_counts.sort_unstable();
        assert_eq!(
            failed_counts,
            vec![1, 2, 3, 4, 5],
            "no lost updates under concurrency"
        );
        assert_eq!(
            blocked, 3,
            "attempts after the fifth see the active 60s lock"
        );
        let records = guard.records_snapshot().await;
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].failed_count, 5);
        assert_eq!(
            records[0].banned_until,
            Some(start_time() + Duration::seconds(60))
        );
        let parsed = parse_bans(&std::fs::read(guard.path()).expect("file")).expect("valid file");
        assert_eq!(parsed[&ip].failed_count, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn startup_handles_missing_and_invalid_files_and_watcher_reloads_repairs_and_deletion() {
        let dir = temp_dir("reload");
        let path = dir.join("bans.json");
        let clock = Arc::new(ManualClock::new(start_time()));
        // 启动缺失 → 创建规范空文件，无审计（此处无 AuditStore 也不报错）。
        let (guard, warnings) = LoginGuard::load(&path, clock.clone()).await;
        assert!(warnings.is_empty());
        let initial = std::fs::read_to_string(&path).expect("created file");
        assert!(initial.ends_with('\n') && initial.contains("\"records\": []"));
        let guard = Arc::new(guard);

        // 自身写入后 reload_once 不回环：last_seen 已同步。
        let ip: IpAddr = "203.0.113.9".parse().expect("ip");
        assert!(matches!(
            guard.attempt(ip, "admin", "wrong").await.expect("fail"),
            LoginAttempt::Failed {
                failed_count: 1,
                ..
            }
        ));
        assert_eq!(
            guard.reload_once().await,
            BanReloadOutcome::Unchanged,
            "own persist must not look like external change"
        );

        // 外部合法编辑 → Loaded；相同字节再次轮询 → Unchanged。
        let mut edited = BTreeMap::new();
        edited.insert(
            "203.0.113.7".parse::<IpAddr>().expect("ip"),
            BanRecord {
                ip: "203.0.113.7".parse().expect("ip"),
                failed_count: 5,
                permanent: false,
                banned_until: Some(clock.now() + Duration::seconds(60)),
                updated_at: clock.now(),
            },
        );
        edited.insert(
            "203.0.113.3".parse::<IpAddr>().expect("ip"),
            BanRecord {
                ip: "203.0.113.3".parse().expect("ip"),
                failed_count: 10,
                permanent: false,
                banned_until: Some(clock.now() + Duration::seconds(600)),
                updated_at: clock.now(),
            },
        );
        edited.insert(
            "203.0.113.5".parse::<IpAddr>().expect("ip"),
            BanRecord {
                ip: "203.0.113.5".parse().expect("ip"),
                failed_count: 10,
                permanent: false,
                banned_until: Some(clock.now() - Duration::seconds(5)),
                updated_at: clock.now(),
            },
        );
        let valid_bytes = serialize_bans(&edited, clock.now());
        std::fs::write(&path, &valid_bytes).expect("external valid write");
        assert_eq!(
            guard.reload_once().await,
            BanReloadOutcome::Loaded { record_count: 3 }
        );
        assert_eq!(guard.reload_once().await, BanReloadOutcome::Unchanged);
        let view = guard.snapshot_view().await;
        let ips: Vec<&str> = view
            .records
            .iter()
            .map(|record| record.ip.as_str())
            .collect();
        assert_eq!(
            ips,
            vec!["203.0.113.3", "203.0.113.5", "203.0.113.7"],
            "failedCount desc, ip asc"
        );
        assert_eq!(view.records[0].stage, "ban_10m");
        assert!(view.records[0].active);
        assert!(!view.records[1].active, "expired temporary lock");
        assert_eq!(view.records[1].stage, "ban_10m");
        assert!(view.records[2].active);
        assert_eq!(view.records[2].stage, "ban_1m");

        // 外部写坏 → Invalid 保留旧状态且不改坏文件；相同坏内容再次轮询去重为 Unchanged。
        let bad = b"{not valid json";
        std::fs::write(&path, bad).expect("external bad write");
        let invalid = guard.reload_once().await;
        assert!(
            matches!(invalid, BanReloadOutcome::Invalid { .. }),
            "outcome={invalid:?}"
        );
        assert_eq!(std::fs::read(&path).expect("bad file preserved"), bad);
        assert_eq!(
            guard.reload_once().await,
            BanReloadOutcome::Unchanged,
            "same invalid bytes are not re-reported"
        );
        assert_eq!(
            guard.record_count().await,
            3,
            "invalid external edit keeps last valid state"
        );
        assert!(matches!(
            guard
                .attempt("203.0.113.7".parse().expect("ip"), "admin", TEST_PASSWORD)
                .await
                .expect("blocked"),
            LoginAttempt::Blocked { .. }
        ));

        // 修复为与上次成功应用相同的内容：内存已是该状态且摘要相同 → 不重复应用/审计
        // （architecture §6.4：仅 sha256(bytes) != last_applied_bytes_hash 才替换并产生 changed 审计）。
        std::fs::write(&path, &valid_bytes).expect("repair valid");
        assert_eq!(guard.reload_once().await, BanReloadOutcome::Unchanged);
        assert_eq!(guard.record_count().await, 3);
        assert_eq!(guard.reload_once().await, BanReloadOutcome::Unchanged);

        // 运行中删除 → 清空并重建空文件、Deleted 审计细节（outcome）；下一轮 Unchanged。
        std::fs::remove_file(&path).expect("delete bans.json");
        assert_eq!(
            guard.reload_once().await,
            BanReloadOutcome::Deleted { record_count: 0 }
        );
        assert_eq!(guard.record_count().await, 0);
        let rebuilt = std::fs::read_to_string(&path).expect("rebuilt file");
        assert!(rebuilt.contains("\"records\": []"));
        assert_eq!(guard.reload_once().await, BanReloadOutcome::Unchanged);

        // 启动非法：空记录、保留坏字节、warn；同坏内容不重复；外部修复后可加载。
        let dir2 = temp_dir("startup-invalid");
        let path2 = dir2.join("bans.json");
        let bad_start = b"{\"version\":2,\"records\":[]}";
        std::fs::write(&path2, bad_start).expect("seed bad startup file");
        let (guard2, warnings2) = LoginGuard::load(&path2, clock.clone()).await;
        assert_eq!(warnings2.len(), 1);
        assert_eq!(guard2.record_count().await, 0);
        assert_eq!(
            std::fs::read(&path2).expect("bad file preserved"),
            bad_start
        );
        assert_eq!(guard2.reload_once().await, BanReloadOutcome::Unchanged);
        std::fs::write(&path2, &valid_bytes).expect("repair after bad startup");
        assert_eq!(
            guard2.reload_once().await,
            BanReloadOutcome::Loaded { record_count: 3 }
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[tokio::test]
    async fn watcher_applies_external_edit_audits_and_handles_deletion() {
        let dir = temp_dir("watcher");
        let path = dir.join("bans.json");
        let clock = Arc::new(ManualClock::new(start_time()));
        let (guard, _) = LoginGuard::load(&path, clock.clone()).await;
        let guard = Arc::new(guard);
        let audit = AuditStore::open(dir.join("audit.jsonl")).expect("audit store");
        let sessions = crate::auth::session::SessionStore::new();
        let cancel = CancellationToken::new();
        let task = start_bans_watcher(
            guard.clone(),
            audit.clone(),
            sessions.clone(),
            cancel.clone(),
        );

        let ip: IpAddr = "203.0.113.77".parse().expect("ip");
        let legacy_session = sessions.create(ip, 600, clock.now()).await;
        let mut edited = BTreeMap::new();
        edited.insert(
            ip,
            BanRecord {
                ip,
                failed_count: 5,
                permanent: false,
                banned_until: Some(clock.now() + Duration::seconds(60)),
                updated_at: clock.now(),
            },
        );
        std::fs::write(&path, serialize_bans(&edited, clock.now())).expect("external edit");
        let deadline = tokio::time::Instant::now() + StdDuration::from_secs(2);
        while (guard.record_count().await == 0
            || sessions
                .query(&legacy_session.id, clock.now())
                .await
                .is_some())
            && tokio::time::Instant::now() < deadline
        {
            tokio::time::sleep(StdDuration::from_millis(30)).await;
        }
        assert_eq!(
            guard.record_count().await,
            1,
            "watcher must reload valid external edit within 2s"
        );
        assert!(
            sessions
                .query(&legacy_session.id, clock.now())
                .await
                .is_none(),
            "external hot-loaded ban must invalidate existing sessions for the banned IP"
        );
        let events = audit
            .query(&Default::default())
            .await
            .expect("audit query")
            .items;
        assert_eq!(events.len(), 1, "one bans.reload audit event: {events:?}");
        assert_eq!(events[0].action, "bans.reload");
        assert_eq!(events[0].result, AuditResult::Success);
        assert_eq!(events[0].actor, "system");
        assert_eq!(events[0].source_ip, "system");
        assert_eq!(events[0].detail, json!({"recordCount": 1, "changed": true}));

        // 删除后 watcher 重建空文件并记录 deleted 审计。
        std::fs::remove_file(&path).expect("delete");
        let deadline = tokio::time::Instant::now() + StdDuration::from_secs(2);
        while guard.record_count().await != 0 && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(StdDuration::from_millis(30)).await;
        }
        assert_eq!(guard.record_count().await, 0);
        assert!(path.exists(), "watcher recreates empty bans.json");
        let deadline = tokio::time::Instant::now() + StdDuration::from_secs(2);
        let mut events = Vec::new();
        while tokio::time::Instant::now() < deadline {
            events = audit
                .query(&Default::default())
                .await
                .expect("audit query")
                .items;
            if events.len() >= 2 {
                break;
            }
            tokio::time::sleep(StdDuration::from_millis(30)).await;
        }
        let deleted = events
            .iter()
            .find(|event| event.detail.get("deleted").is_some())
            .expect("deleted audit event");
        assert_eq!(deleted.detail, json!({"deleted": true, "recordCount": 0}));
        cancel.cancel();
        let _ = tokio::time::timeout(StdDuration::from_secs(1), task).await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
