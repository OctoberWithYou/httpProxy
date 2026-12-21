//! 管理 API 错误模型：错误信封 [`ApiError`]、机器码 [`ErrorCode`] 与字段级错误 [`FieldError`]。
//!
//! 错误码与 HTTP 状态码的对应关系以 `docs/api-contract.md` §1.3/§2 为准；`ApiError` 的
//! [`serde::Serialize`] 输出即契约中的错误信封 `{"error":{"code","message","details"?}}`
//! （`details` 为空时省略），HTTP 层可直接把 `ApiError` 序列化为响应体。

use std::fmt;

use http::StatusCode;
use serde::{Deserialize, Serialize, Serializer};

/// 管理 API 机器码（`error.code`），共 14 项，取值与 `docs/api-contract.md` §2 一致。
///
/// 枚举的 [`ErrorCode::as_str`] 返回对外 JSON 中使用的 `SCREAMING_SNAKE_CASE` 字符串。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// 400：JSON 语法错误、请求体不是 JSON 对象等结构性错误。
    BadRequest,
    /// 401：缺少/无效/过期/已注销/因封禁失效的会话。
    Unauthenticated,
    /// 401：登录凭据错误且本次未触发封禁。
    InvalidCredentials,
    /// 403：有效会话的写请求缺少或携带错误的 `X-CSRF-Token`。
    CsrfInvalid,
    /// 404：实例/路由/查询对象不存在。
    NotFound,
    /// 405：路径存在但 HTTP 方法不允许。
    MethodNotAllowed,
    /// 409：实例端口或 `adminPort` 与其它监听端口配置冲突。
    PortConflict,
    /// 409：`start` 时操作系统端口绑定失败（被外部进程占用）。
    PortInUse,
    /// 409：实例名称（trim、大小写不敏感）重复。
    NameConflict,
    /// 409：对运行中的实例提交结构字段修改或删除。
    InstanceRunning,
    /// 413：管理 JSON 请求体超过 1 MiB（数据面同名错误码见代理契约）。
    PayloadTooLarge,
    /// 422：字段/查询参数的类型、范围、枚举、格式非法，或未知/只读字段。
    ValidationFailed,
    /// 429：登录失败触发封禁，或封禁锁定期内继续尝试登录。
    IpBanned,
    /// 500：未预期错误或持久化失败；对外只返回通用消息。
    InternalError,
}

impl ErrorCode {
    /// 全部错误码（顺序与 `docs/api-contract.md` §2 表格一致，便于测试穷举与文档生成）。
    pub const ALL: [ErrorCode; 14] = [
        ErrorCode::BadRequest,
        ErrorCode::Unauthenticated,
        ErrorCode::InvalidCredentials,
        ErrorCode::CsrfInvalid,
        ErrorCode::NotFound,
        ErrorCode::MethodNotAllowed,
        ErrorCode::PortConflict,
        ErrorCode::PortInUse,
        ErrorCode::NameConflict,
        ErrorCode::InstanceRunning,
        ErrorCode::PayloadTooLarge,
        ErrorCode::ValidationFailed,
        ErrorCode::IpBanned,
        ErrorCode::InternalError,
    ];

    /// 返回对外 JSON 中的机器码字符串（如 `"VALIDATION_FAILED"`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "BAD_REQUEST",
            ErrorCode::Unauthenticated => "UNAUTHENTICATED",
            ErrorCode::InvalidCredentials => "INVALID_CREDENTIALS",
            ErrorCode::CsrfInvalid => "CSRF_INVALID",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::MethodNotAllowed => "METHOD_NOT_ALLOWED",
            ErrorCode::PortConflict => "PORT_CONFLICT",
            ErrorCode::PortInUse => "PORT_IN_USE",
            ErrorCode::NameConflict => "NAME_CONFLICT",
            ErrorCode::InstanceRunning => "INSTANCE_RUNNING",
            ErrorCode::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            ErrorCode::ValidationFailed => "VALIDATION_FAILED",
            ErrorCode::IpBanned => "IP_BANNED",
            ErrorCode::InternalError => "INTERNAL_ERROR",
        }
    }

    /// 该错误码在管理 API 中对应的 HTTP 状态码。
    pub const fn status(self) -> StatusCode {
        match self {
            ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
            ErrorCode::Unauthenticated | ErrorCode::InvalidCredentials => StatusCode::UNAUTHORIZED,
            ErrorCode::CsrfInvalid => StatusCode::FORBIDDEN,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            ErrorCode::PortConflict
            | ErrorCode::PortInUse
            | ErrorCode::NameConflict
            | ErrorCode::InstanceRunning => StatusCode::CONFLICT,
            ErrorCode::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::ValidationFailed => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::IpBanned => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 字段级校验/冲突错误：`details[]` 中的一项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    /// 规范 JSON 字段名（camelCase）或查询参数名，例如 `"metricsIntervalSeconds"`。
    pub field: String,
    /// 可读的中文错误说明，不得包含秘密或内部路径。
    pub message: String,
}

impl FieldError {
    /// 构造一个字段级错误。
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// 管理 API 错误：HTTP 状态码、稳定的机器码、可读消息与可选字段级明细。
///
/// 序列化结果即 `docs/api-contract.md` §1.3 的错误信封：
///
/// ```
/// use http::StatusCode;
/// use httpx_types::{ApiError, FieldError};
///
/// let error = ApiError::validation(
///     "配置校验失败",
///     vec![FieldError::new("adminPort", "必须在 1–65535 之间")],
/// );
/// assert_eq!(error.status, StatusCode::UNPROCESSABLE_ENTITY);
/// let body = serde_json::to_value(&error).expect("serializable");
/// assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
/// assert_eq!(body["error"]["details"][0]["field"], "adminPort");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{status} {code}: {message}")]
pub struct ApiError {
    /// 响应使用的 HTTP 状态码。
    pub status: StatusCode,
    /// 稳定的机器码字符串；取值由 [`ErrorCode::as_str`] 定义。
    pub code: &'static str,
    /// 可读错误消息；面向客户端，不得泄露堆栈、内部路径或秘密。
    pub message: String,
    /// 字段级明细；仅校验/冲突类错误使用，为空时序列化输出中省略该键。
    pub details: Vec<FieldError>,
}

impl ApiError {
    /// 以状态码、错误码与消息构造错误（无 `details`）。
    pub fn new(status: StatusCode, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.as_str(),
            message: message.into(),
            details: Vec::new(),
        }
    }

    /// 追加若干字段级明细并返回自身，便于链式构造。
    pub fn with_details(mut self, details: impl IntoIterator<Item = FieldError>) -> Self {
        self.details.extend(details);
        self
    }

    /// 追加单条字段级明细并返回自身。
    pub fn with_field(mut self, field: impl Into<String>, message: impl Into<String>) -> Self {
        self.details.push(FieldError::new(field, message));
        self
    }

    /// 400 `BAD_REQUEST`：JSON 语法错误或请求体不是 JSON 对象。
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message)
    }

    /// 422 `VALIDATION_FAILED`：携带完整字段级明细与自定义消息。
    pub fn validation(message: impl Into<String>, details: Vec<FieldError>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::ValidationFailed,
            message,
        )
        .with_details(details)
    }

    /// 422 `VALIDATION_FAILED`：使用默认消息「请求参数校验失败」。
    pub fn validation_fields(details: Vec<FieldError>) -> Self {
        Self::validation("请求参数校验失败", details)
    }

    /// 422 `VALIDATION_FAILED`：只含一个字段错误的便捷构造器。
    pub fn validation_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::validation_fields(vec![FieldError::new(field, message)])
    }

    /// 401 `UNAUTHENTICATED`。
    pub fn unauthenticated(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthenticated,
            message,
        )
    }

    /// 401 `INVALID_CREDENTIALS`（登录凭据错误且未触发封禁）。
    pub fn invalid_credentials(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            ErrorCode::InvalidCredentials,
            message,
        )
    }

    /// 403 `CSRF_INVALID`。
    pub fn csrf_invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, ErrorCode::CsrfInvalid, message)
    }

    /// 404 `NOT_FOUND`。
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, ErrorCode::NotFound, message)
    }

    /// 405 `METHOD_NOT_ALLOWED`（HTTP 层另行附加 `Allow` 头）。
    pub fn method_not_allowed(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            ErrorCode::MethodNotAllowed,
            message,
        )
    }

    /// 409 冲突类错误的通用构造器；`code` 应为 `PORT_CONFLICT` / `PORT_IN_USE` /
    /// `NAME_CONFLICT` / `INSTANCE_RUNNING` 之一。
    pub fn conflict(code: ErrorCode, message: impl Into<String>, details: Vec<FieldError>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message).with_details(details)
    }

    /// 409 `PORT_CONFLICT`。
    pub fn port_conflict(details: Vec<FieldError>) -> Self {
        Self::conflict(ErrorCode::PortConflict, "端口冲突", details)
    }

    /// 409 `PORT_IN_USE`（返回 200 前的业务失败，HTTP 层可补充 `details`）。
    pub fn port_in_use(message: impl Into<String>, details: Vec<FieldError>) -> Self {
        Self::conflict(ErrorCode::PortInUse, message, details)
    }

    /// 409 `NAME_CONFLICT`：默认附加 `details: [{field, message}]`。
    pub fn name_conflict(field: impl Into<String>, message: impl Into<String>) -> Self {
        let message = message.into();
        Self::conflict(
            ErrorCode::NameConflict,
            message.clone(),
            vec![FieldError::new(field, message)],
        )
    }

    /// 409 `INSTANCE_RUNNING`：附加被拒绝的结构字段明细。
    pub fn instance_running(details: Vec<FieldError>) -> Self {
        Self::conflict(
            ErrorCode::InstanceRunning,
            "实例运行中，不能修改结构字段",
            details,
        )
    }

    /// 413 `PAYLOAD_TOO_LARGE`。
    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::PayloadTooLarge,
            message,
        )
    }

    /// 429 `IP_BANNED`（登录 handler 另行附加顶层 `ban` 等字段）。
    pub fn ip_banned(message: impl Into<String>) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, ErrorCode::IpBanned, message)
    }

    /// 500 `INTERNAL_ERROR`：`message` 必须是通用消息，详情只进日志。
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::InternalError,
            message,
        )
    }
}

impl Serialize for ApiError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        #[derive(Serialize)]
        struct ErrorBody<'a> {
            code: &'a str,
            message: &'a str,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            details: &'a Vec<FieldError>,
        }

        #[derive(Serialize)]
        struct Envelope<'a> {
            error: ErrorBody<'a>,
        }

        Envelope {
            error: ErrorBody {
                code: self.code,
                message: &self.message,
                details: &self.details,
            },
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_match_contract_strings_and_statuses() {
        let expected = [
            ("BAD_REQUEST", 400),
            ("UNAUTHENTICATED", 401),
            ("INVALID_CREDENTIALS", 401),
            ("CSRF_INVALID", 403),
            ("NOT_FOUND", 404),
            ("METHOD_NOT_ALLOWED", 405),
            ("PORT_CONFLICT", 409),
            ("PORT_IN_USE", 409),
            ("NAME_CONFLICT", 409),
            ("INSTANCE_RUNNING", 409),
            ("PAYLOAD_TOO_LARGE", 413),
            ("VALIDATION_FAILED", 422),
            ("IP_BANNED", 429),
            ("INTERNAL_ERROR", 500),
        ];
        assert_eq!(ErrorCode::ALL.len(), expected.len());
        for (code, (name, status)) in ErrorCode::ALL.iter().zip(expected.iter()) {
            assert_eq!(code.as_str(), *name);
            assert_eq!(code.status().as_u16(), *status);
            assert_eq!(code.to_string(), *name);
            assert_eq!(
                serde_json::to_value(code).expect("serializable"),
                serde_json::json!(name)
            );
        }
        let unique: std::collections::BTreeSet<&str> =
            ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
        assert_eq!(unique.len(), 14, "error codes must be unique");
    }

    #[test]
    fn envelope_omits_empty_details_and_includes_fields_when_present() {
        let plain = ApiError::not_found("实例不存在");
        let value = serde_json::to_value(&plain).expect("serializable");
        assert_eq!(
            value,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "实例不存在"}})
        );
        assert!(value["error"].get("details").is_none());

        let detailed = ApiError::validation_field("adminPort", "必须在 1–65535 之间");
        let value = serde_json::to_value(&detailed).expect("serializable");
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(value["error"]["message"], "请求参数校验失败");
        assert_eq!(
            value["error"]["details"],
            serde_json::json!([{"field": "adminPort", "message": "必须在 1–65535 之间"}])
        );
    }

    #[test]
    fn convenience_constructors_carry_expected_status_code_and_details() {
        let cases: Vec<(ApiError, StatusCode, ErrorCode)> = vec![
            (
                ApiError::bad_request("x"),
                StatusCode::BAD_REQUEST,
                ErrorCode::BadRequest,
            ),
            (
                ApiError::unauthenticated("x"),
                StatusCode::UNAUTHORIZED,
                ErrorCode::Unauthenticated,
            ),
            (
                ApiError::invalid_credentials("x"),
                StatusCode::UNAUTHORIZED,
                ErrorCode::InvalidCredentials,
            ),
            (
                ApiError::csrf_invalid("x"),
                StatusCode::FORBIDDEN,
                ErrorCode::CsrfInvalid,
            ),
            (
                ApiError::not_found("x"),
                StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
            ),
            (
                ApiError::method_not_allowed("x"),
                StatusCode::METHOD_NOT_ALLOWED,
                ErrorCode::MethodNotAllowed,
            ),
            (
                ApiError::port_conflict(vec![FieldError::new("adminPort", "冲突")]),
                StatusCode::CONFLICT,
                ErrorCode::PortConflict,
            ),
            (
                ApiError::port_in_use("x", Vec::new()),
                StatusCode::CONFLICT,
                ErrorCode::PortInUse,
            ),
            (
                ApiError::name_conflict("name", "重复"),
                StatusCode::CONFLICT,
                ErrorCode::NameConflict,
            ),
            (
                ApiError::instance_running(vec![FieldError::new("targetPort", "运行中")]),
                StatusCode::CONFLICT,
                ErrorCode::InstanceRunning,
            ),
            (
                ApiError::payload_too_large("x"),
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::PayloadTooLarge,
            ),
            (
                ApiError::validation_field("f", "m"),
                StatusCode::UNPROCESSABLE_ENTITY,
                ErrorCode::ValidationFailed,
            ),
            (
                ApiError::ip_banned("x"),
                StatusCode::TOO_MANY_REQUESTS,
                ErrorCode::IpBanned,
            ),
            (
                ApiError::internal("x"),
                StatusCode::INTERNAL_SERVER_ERROR,
                ErrorCode::InternalError,
            ),
        ];
        for (error, status, code) in cases {
            assert_eq!(error.status, status, "{}", error.code);
            assert_eq!(error.code, code.as_str());
            assert_eq!(error.status, code.status());
            assert!(!error.to_string().is_empty());
        }
        let named = ApiError::name_conflict("name", "实例名称已存在");
        assert_eq!(
            named.details,
            vec![FieldError::new("name", "实例名称已存在")]
        );
        let chained = ApiError::bad_request("bad")
            .with_field("a", "1")
            .with_details([FieldError::new("b", "2")]);
        assert_eq!(chained.details.len(), 2);
        assert_eq!(FieldError::new("x", "y").to_string(), "x: y");
    }
}
