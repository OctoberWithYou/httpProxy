//! `bans.json` 数据结构、规范解析/序列化与可注入时钟（architecture §6.4、config.md §5）。
//!
//! 文件校验严格：UTF-8 JSON object、`version` 必须为 1、`records` 必须为数组、每条记录字段类型/
//! 范围合法、规范化 IP 唯一（IPv4-mapped→IPv4）、时间 RFC3339 带时区；未知字段忽略。`failedCount>=15`
//! 规范化为永久且 `bannedUntil=null`；`permanent=true` 强制 `bannedUntil=null`。序列化固定字段顺序、
//! 2 空格 pretty、末尾换行，记录按 `ip` 字符串升序。

use std::collections::BTreeMap;
use std::fmt::Display;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Duration, SubsecRound, Utc};
use serde::Serialize;

use httpx_types::time::{format_rfc3339_millis, parse_rfc3339};

/// `bans.json` 规范版本。
pub const BANS_VERSION: u32 = 1;
/// `failedCount` 上限（超过视为非法文件）。
pub const BANS_MAX_FAILED_COUNT: u64 = 1_000_000;

/// 可注入时钟（登录防护/会话/测试共用）。
pub trait Clock: Send + Sync {
    /// 当前 UTC 时刻。
    fn now(&self) -> DateTime<Utc>;
}

/// 系统时钟（生产默认）。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// 手动时钟（单测注入；`advance` 推进，`set` 设定）。
#[derive(Clone, Debug)]
pub struct ManualClock {
    now: Arc<Mutex<DateTime<Utc>>>,
}

impl ManualClock {
    /// 以指定初始时刻创建。
    pub fn new(now: DateTime<Utc>) -> Self {
        Self {
            now: Arc::new(Mutex::new(now)),
        }
    }

    /// 推进时钟（可负向，用于边界测试）。
    pub fn advance(&self, delta: Duration) {
        let mut guard = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *guard += delta;
    }

    /// 设定绝对时刻。
    pub fn set(&self, now: DateTime<Utc>) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> DateTime<Utc> {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 规范化 IP：IPv4-mapped IPv6 → IPv4；其余 IPv6 保持（标准库 Display 为小写压缩）。
pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
    }
}

/// 单个 IP 的登录失败累计/封禁记录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BanRecord {
    /// 规范化 IP。
    pub ip: IpAddr,
    /// 累计失败次数（1..=1_000_000；>=15 视为永久）。
    pub failed_count: u32,
    /// 是否永久封禁。
    pub permanent: bool,
    /// 临时封禁截止时刻（UTC）；永久/未锁定为 `None`。
    pub banned_until: Option<DateTime<Utc>>,
    /// 记录最近更新时刻（UTC）。
    pub updated_at: DateTime<Utc>,
}

impl BanRecord {
    /// 有效永久状态：`permanent==true` 或 `failedCount>=15`。
    pub fn is_permanent(&self) -> bool {
        self.permanent || self.failed_count >= 15
    }

    /// 当前是否处于锁定期（永久，或临时封禁 `now < bannedUntil`；到期时刻不锁定）。
    pub fn is_locked(&self, now: DateTime<Utc>) -> bool {
        self.is_permanent() || self.banned_until.is_some_and(|until| now < until)
    }

    /// API `stage`：`counting`（1–4）/`ban_1m`（5–9）/`ban_10m`（10–14）/`permanent`（>=15 或永久）。
    pub fn stage(&self) -> &'static str {
        if self.is_permanent() {
            "permanent"
        } else if self.failed_count >= 10 {
            "ban_10m"
        } else if self.failed_count >= 5 {
            "ban_1m"
        } else {
            "counting"
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BansFileOut {
    version: u32,
    updated_at: String,
    records: Vec<BanRecordOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BanRecordOut {
    ip: String,
    failed_count: u32,
    permanent: bool,
    banned_until: Option<String>,
    updated_at: String,
}

/// 序列化规范 `bans.json`：pretty 2 空格 + 末尾 `\n`；顶层 `updatedAt=now`；记录按 `ip` 字符串升序；
/// 永久记录 `bannedUntil=null`。
pub fn serialize_bans(records: &BTreeMap<IpAddr, BanRecord>, now: DateTime<Utc>) -> Vec<u8> {
    let mut ordered: Vec<&BanRecord> = records.values().collect();
    ordered.sort_by_key(|record| record.ip.to_string());
    let records_out = ordered
        .into_iter()
        .map(|record| {
            let permanent = record.is_permanent();
            BanRecordOut {
                ip: record.ip.to_string(),
                failed_count: record.failed_count,
                permanent,
                banned_until: if permanent {
                    None
                } else {
                    record.banned_until.map(format_rfc3339_millis)
                },
                updated_at: format_rfc3339_millis(record.updated_at),
            }
        })
        .collect();
    let file = BansFileOut {
        version: BANS_VERSION,
        updated_at: format_rfc3339_millis(now),
        records: records_out,
    };
    let mut bytes = serde_json::to_vec_pretty(&file).unwrap_or_else(|_| b"{}".to_vec());
    if bytes.last() != Some(&b'\n') {
        bytes.push(b'\n');
    }
    bytes
}

fn parse_time_field(
    value: Option<&serde_json::Value>,
    field: &str,
) -> Result<DateTime<Utc>, String> {
    let text = value
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("{field} 必须为 RFC3339 字符串"))?;
    parse_rfc3339(text).map_err(|_| format!("{field} 不是合法 RFC3339 时间"))
}

/// 解析并校验 `bans.json` 原始字节，返回规范化记录（以规范 IP 为 key 的 `BTreeMap`）。
///
/// 校验失败返回不含输入内容的可读原因；调用方保留旧内存状态/坏文件。`updatedAt` 顶层字段忽略；
/// 记录缺失/`null` 的 `updatedAt` 以当前时刻补齐。
pub fn parse_bans(bytes: &[u8]) -> Result<BTreeMap<IpAddr, BanRecord>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "bans.json 不是合法 UTF-8".to_owned())?;
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("JSON 语法错误: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "顶层必须为 JSON object".to_owned())?;
    let version = object.get("version").and_then(serde_json::Value::as_u64);
    if version != Some(u64::from(BANS_VERSION)) {
        return Err("version 必须为 1".to_owned());
    }
    let raw_records = object
        .get("records")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "records 必须为数组".to_owned())?;
    let now = Utc::now().trunc_subsecs(3);
    let mut records = BTreeMap::new();
    for (index, raw) in raw_records.iter().enumerate() {
        let record = raw
            .as_object()
            .ok_or_else(|| format!("records[{index}] 必须为对象"))?;
        let ip_text = record
            .get("ip")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("records[{index}].ip 缺失或不是字符串"))?;
        let ip: IpAddr = ip_text
            .parse()
            .map_err(|_| format!("records[{index}].ip 非法"))?;
        let ip = canonical_ip(ip);
        if records.contains_key(&ip) {
            return Err(format!("records[{index}] 重复 IP {}", ip));
        }
        let failed_count = record
            .get("failedCount")
            .and_then(serde_json::Value::as_u64)
            .filter(|count| (1..=BANS_MAX_FAILED_COUNT).contains(count))
            .ok_or_else(|| format!("records[{index}].failedCount 必须为 1..=1000000 的整数"))?
            as u32;
        let permanent = record
            .get("permanent")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| format!("records[{index}].permanent 必须为布尔值"))?;
        let banned_until: Option<DateTime<Utc>> = match record.get("bannedUntil") {
            Some(serde_json::Value::Null) | None => None,
            Some(_) => {
                Some(parse_time_field(record.get("bannedUntil"), "bannedUntil")?.trunc_subsecs(3))
            }
        };
        let updated_at = match record.get("updatedAt") {
            None | Some(serde_json::Value::Null) => now,
            Some(_) => parse_time_field(record.get("updatedAt"), "updatedAt")?.trunc_subsecs(3),
        };
        let effective_permanent = permanent || failed_count >= 15;
        records.insert(
            ip,
            BanRecord {
                ip,
                failed_count,
                permanent: effective_permanent,
                banned_until: if effective_permanent {
                    None
                } else {
                    banned_until
                },
                updated_at,
            },
        );
    }
    Ok(records)
}

/// 便于调用方展示的错误包装（无秘密）。
pub fn describe_error(error: &dyn Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(text: &str) -> DateTime<Utc> {
        parse_rfc3339(text).expect("test timestamp")
    }

    #[test]
    fn parse_normalizes_and_serialize_is_canonical_sorted_and_roundtrips() {
        let raw = br#"{
            "version": 1,
            "updatedAt": "2026-12-21T00:00:00Z",
            "ignoredTop": true,
            "records": [
                {"ip":"10.0.0.10","failedCount":5,"permanent":false,"bannedUntil":"2026-12-21T00:02:00+01:00","updatedAt":"2026-12-21T00:00:00Z","extra":1},
                {"ip":"10.0.0.2","failedCount":15,"permanent":false,"bannedUntil":"2026-12-21T00:05:00Z","updatedAt":"2026-12-21T00:00:00Z"},
                {"ip":"::ffff:127.0.0.1","failedCount":1,"permanent":false,"bannedUntil":null,"updatedAt":"2026-12-21T00:00:00Z"},
                {"ip":"2001:db8::1","failedCount":10,"permanent":true,"bannedUntil":"2026-12-21T00:05:00Z"}
            ]
        }"#;
        let records = parse_bans(raw).expect("valid bans file");
        assert_eq!(records.len(), 4);
        let v4_mapped = records
            .get(&"127.0.0.1".parse::<IpAddr>().expect("ip"))
            .expect("mapped normalized");
        assert_eq!(v4_mapped.failed_count, 1);
        let permanent = records
            .get(&"10.0.0.2".parse::<IpAddr>().expect("ip"))
            .expect("record");
        assert!(permanent.permanent && permanent.banned_until.is_none());
        assert_eq!(permanent.failed_count, 15);
        assert_eq!(permanent.stage(), "permanent");
        let temp = records
            .get(&"10.0.0.10".parse::<IpAddr>().expect("ip"))
            .expect("record");
        assert_eq!(temp.banned_until, Some(ts("2026-12-20T23:02:00Z")));
        assert_eq!(temp.stage(), "ban_1m");
        assert!(temp.is_locked(ts("2026-12-20T23:01:00Z")));
        assert!(!temp.is_locked(ts("2026-12-20T23:02:00Z")));
        let forced_permanent = records
            .get(&"2001:db8::1".parse::<IpAddr>().expect("ip"))
            .expect("record");
        assert!(forced_permanent.permanent && forced_permanent.banned_until.is_none());

        let now = ts("2026-12-21T00:00:00Z");
        let bytes = serialize_bans(&records, now);
        let text = String::from_utf8(bytes.clone()).expect("utf8");
        assert!(text.ends_with("}\n"));
        assert!(text.contains("  \"version\": 1,"));
        assert!(text.contains("  \"updatedAt\": \"2026-12-21T00:00:00.000Z\","));
        let pos_2 = text.find("\"ip\": \"10.0.0.2\"").expect("10.0.0.2");
        let pos_10 = text.find("\"ip\": \"10.0.0.10\"").expect("10.0.0.10");
        let pos_127 = text.find("\"ip\": \"127.0.0.1\"").expect("127");
        let pos_v6 = text.find("\"ip\": \"2001:db8::1\"").expect("v6");
        assert!(
            pos_10 < pos_2 && pos_2 < pos_127 && pos_127 < pos_v6,
            "records sorted by ip string (10.0.0.10 < 10.0.0.2): {text}"
        );
        assert!(text.contains("\"bannedUntil\": null"));
        let roundtrip = parse_bans(&bytes).expect("roundtrip parse");
        assert_eq!(roundtrip, records);
    }

    #[test]
    fn invalid_documents_are_rejected_without_panicking() {
        let invalid: Vec<(&str, &[u8])> = vec![
            ("non-utf8", &[0xff, 0xfe]),
            ("non-object", b"[]"),
            ("missing-version", br#"{"records":[]}"#),
            ("wrong-version", br#"{"version":2,"records":[]}"#),
            ("records-not-array", br#"{"version":1,"records":{}}"#),
            ("record-not-object", br#"{"version":1,"records":[1]}"#),
            ("bad-ip", br#"{"version":1,"records":[{"ip":"not-an-ip","failedCount":1,"permanent":false,"bannedUntil":null}]}"#),
            ("dup-canonical-ip", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":1,"permanent":false,"bannedUntil":null},{"ip":"::ffff:127.0.0.1","failedCount":2,"permanent":false,"bannedUntil":null}]}"#),
            ("failed-zero", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":0,"permanent":false,"bannedUntil":null}]}"#),
            ("failed-too-large", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":1000001,"permanent":false,"bannedUntil":null}]}"#),
            ("failed-string", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":"5","permanent":false,"bannedUntil":null}]}"#),
            ("permanent-string", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":1,"permanent":"false","bannedUntil":null}]}"#),
            ("bad-banned-until", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":1,"permanent":false,"bannedUntil":"tomorrow"}]}"#),
            ("bad-updated-at", br#"{"version":1,"records":[{"ip":"127.0.0.1","failedCount":1,"permanent":false,"bannedUntil":null,"updatedAt":"nope"}]}"#),
        ];
        for (label, bytes) in invalid {
            assert!(parse_bans(bytes).is_err(), "case {label} must be rejected");
        }
    }

    #[test]
    fn canonical_ip_maps_v4_mapped_and_manual_clock_advances() {
        assert_eq!(
            canonical_ip("::ffff:192.0.2.1".parse().expect("ip")),
            "192.0.2.1".parse::<IpAddr>().expect("ip")
        );
        assert_eq!(
            canonical_ip("2001:db8::1".parse().expect("ip")).to_string(),
            "2001:db8::1"
        );
        let start = ts("2026-12-21T00:00:00Z");
        let clock = ManualClock::new(start);
        assert_eq!(clock.now(), start);
        clock.advance(Duration::seconds(60));
        assert_eq!(clock.now(), start + Duration::seconds(60));
        clock.set(start);
        assert_eq!(clock.now(), start);
        assert!(SystemClock.now().timestamp() > 0);
    }
}
