//! UTC RFC3339 时间工具：固定毫秒 3 位 + `Z` 的输出格式、接受 `Z`/偏移的解析辅助，以及供
//! `chrono::DateTime<Utc>` 字段使用的 serde 适配模块 [`rfc3339_millis`]。
//!
//! 契约（`docs/api-contract.md` §1.4）：所有 API 时间均为 UTC RFC3339 字符串、毫秒固定 3 位并以
//! `Z` 结尾，例如 `2026-12-20T12:00:00.000Z`；解析输入接受带 `Z` 或数字偏移的 RFC3339 时间并
//! 统一转换为 UTC。

use chrono::{DateTime, SecondsFormat, Utc};

/// 把 UTC 时间格式化为契约规定的 RFC3339 字符串：毫秒固定 3 位、UTC 以 `Z` 结尾。
///
/// ```
/// use chrono::{TimeZone, Utc};
/// use httpx_types::format_rfc3339_millis;
///
/// let ts = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).single().expect("valid date");
/// assert_eq!(format_rfc3339_millis(ts), "2026-12-20T12:00:00.000Z");
/// ```
pub fn format_rfc3339_millis(timestamp: DateTime<Utc>) -> String {
    timestamp.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// 解析 RFC3339 时间字符串（接受 `Z` 或 `+08:00` 等数字偏移、任意小数秒精度），返回 UTC 时间。
///
/// 解析失败时返回带上下文的中文错误消息，便于 API 查询参数与配置文件校验映射为 422。
pub fn parse_rfc3339(input: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(input)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|error| format!("无效的 RFC3339 时间 {input:?}：{error}"))
}

/// 供 `#[serde(with = "httpx_types::time::rfc3339_millis")]` 使用的 UTC RFC3339 毫秒序列化适配器。
///
/// 序列化固定输出毫秒 3 位 + `Z`；反序列化接受 `Z` 或数字偏移并转换为 UTC。这样
/// `InstanceStatus.since` 等时间字段不会出现 chrono 默认的可变小数位或 `+00:00` 形式。
pub mod rfc3339_millis {
    use super::{format_rfc3339_millis, parse_rfc3339};
    use chrono::{DateTime, Utc};
    use serde::{Deserialize, Deserializer, Serializer};

    /// 把 `DateTime<Utc>` 序列化为 RFC3339 毫秒字符串（`...sssZ`）。
    pub fn serialize<S>(value: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&format_rfc3339_millis(*value))
    }

    /// 从 RFC3339 字符串（`Z` 或数字偏移）反序列化为 `DateTime<Utc>`。
    pub fn deserialize<'de, D>(deserializer: D) -> Result<DateTime<Utc>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        parse_rfc3339(&raw).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Stamp {
        #[serde(with = "rfc3339_millis")]
        at: DateTime<Utc>,
    }

    #[test]
    fn format_always_uses_three_millisecond_digits_and_z() {
        let whole = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .expect("valid date");
        assert_eq!(format_rfc3339_millis(whole), "2026-12-20T12:00:00.000Z");
        let with_micros = whole + chrono::Duration::microseconds(12_340);
        assert_eq!(
            format_rfc3339_millis(with_micros),
            "2026-12-20T12:00:00.012Z"
        );
        let with_millis = whole + chrono::Duration::milliseconds(5);
        assert_eq!(
            format_rfc3339_millis(with_millis),
            "2026-12-20T12:00:00.005Z"
        );
    }

    #[test]
    fn parse_accepts_z_and_numeric_offsets_and_normalizes_to_utc() {
        let z = parse_rfc3339("2026-12-20T12:00:00.000Z").expect("valid Z timestamp");
        let plus8 = parse_rfc3339("2026-12-20T20:00:00+08:00").expect("valid offset timestamp");
        let minus330 =
            parse_rfc3339("2026-12-20T06:30:00-05:30").expect("valid negative offset timestamp");
        assert_eq!(z, plus8);
        assert_eq!(z, minus330);
        assert_eq!(format_rfc3339_millis(z), "2026-12-20T12:00:00.000Z");
        assert_eq!(format_rfc3339_millis(plus8), "2026-12-20T12:00:00.000Z");
        assert_eq!(format_rfc3339_millis(minus330), "2026-12-20T12:00:00.000Z");
        let fractional =
            parse_rfc3339("2026-12-20T12:00:00.123456+00:00").expect("numeric offset accepted");
        assert_eq!(
            format_rfc3339_millis(fractional),
            "2026-12-20T12:00:00.123Z"
        );
    }

    #[test]
    fn parse_rejects_invalid_inputs_with_context() {
        for bad in [
            "",
            "not-a-time",
            "2026-12-20",
            "2026-13-40T00:00:00Z",
            "2026-12-20T12:00:00",
        ] {
            let error = parse_rfc3339(bad).expect_err("must reject invalid RFC3339");
            assert!(
                error.contains("RFC3339"),
                "error should carry context: {error}"
            );
        }
    }

    #[test]
    fn serde_adapter_roundtrips_with_fixed_millisecond_format() {
        let stamp = Stamp {
            at: Utc
                .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
                .single()
                .expect("valid date"),
        };
        let json = serde_json::to_string(&stamp).expect("serializable");
        assert_eq!(json, r#"{"at":"2026-12-20T12:00:00.000Z"}"#);
        let parsed: Stamp = serde_json::from_str(r#"{"at":"2026-12-20T20:00:00.123+08:00"}"#)
            .expect("deserializable");
        assert_eq!(format_rfc3339_millis(parsed.at), "2026-12-20T12:00:00.123Z");
        assert!(serde_json::from_str::<Stamp>(r#"{"at":"yesterday"}"#).is_err());
    }
}
