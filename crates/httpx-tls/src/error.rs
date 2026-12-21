//! 类型化 TLS 错误 [`TlsError`]。
//!
//! 所有错误消息只包含路径、字段语义与解析/校验原因，绝不包含证书或私钥的 PEM 内容，
//! 可直接用于启动日志或管理 API 的 422 字段错误（`tlsCertFile` / `tlsKeyFile`）。
//! 各变体的文档注明其归属字段，便于控制面把校验失败映射到具体字段。
//! 自动自签材料（`<dataDir>/tls/self-signed.{crt,key}`）已存在但损坏/不配对时，统一返回
//! [`TlsError::InvalidSelfSigned`]，在原始原因之外附带“同时删除两文件后重试重新生成”的
//! 恢复指引；配置 PEM 的错误不使用该包装，保持字段映射不变。

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// `httpx-tls` 的统一错误类型。
///
/// 错误按阶段分组：配置成对性/路径 → 读取 → PEM 解析 → rustls 配对校验 → 自签生成/写入；
/// 客户端侧另有服务器名校验、信任根加载与客户端配置构建错误。
#[derive(Debug, Error)]
pub enum TlsError {
    /// 只配置了 `tlsCertFile` 与 `tlsKeyFile` 之一。服务端配置校验应在调用本 crate 前
    /// 就拒绝这种组合；此处兜底，便于库调用方得到明确错误。
    #[error(
        "TLS 证书与私钥必须同时配置或同时留空（tlsCertFile 已配置={cert_configured}，tlsKeyFile 已配置={key_configured}）"
    )]
    IncompletePair {
        /// 是否传入了证书路径。
        cert_configured: bool,
        /// 是否传入了私钥路径。
        key_configured: bool,
    },

    /// `tlsCertFile` 为空字符串（`tlsCertFile` 字段错误）。
    #[error("TLS 证书路径为空")]
    EmptyCertPath,

    /// `tlsKeyFile` 为空字符串（`tlsKeyFile` 字段错误）。
    #[error("TLS 私钥路径为空")]
    EmptyKeyPath,

    /// 无法读取证书文件（`tlsCertFile` 字段错误）：不存在、无权限或不是普通文件。
    #[error("无法读取 TLS 证书文件 {path}: {source}")]
    ReadCertificate {
        /// 已解析的证书文件路径（相对路径已按 `dataDir` 展开）。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: io::Error,
    },

    /// 无法读取私钥文件（`tlsKeyFile` 字段错误）。
    #[error("无法读取 TLS 私钥文件 {path}: {source}")]
    ReadPrivateKey {
        /// 已解析的私钥文件路径。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: io::Error,
    },

    /// 证书 PEM 语法损坏（`tlsCertFile` 字段错误）：例如 base64 非法或区块头/尾不匹配。
    #[error("TLS 证书文件 {path} 不是有效的 PEM: {reason}")]
    InvalidCertificatePem {
        /// 出错的证书文件路径。
        path: PathBuf,
        /// PEM 解析器给出的原因（不含 PEM 内容）。
        reason: String,
    },

    /// 证书 PEM 可读但不含任何 `CERTIFICATE` 区块（`tlsCertFile` 字段错误）。
    #[error("TLS 证书文件 {path} 不包含任何 PEM 证书")]
    NoCertificates {
        /// 出错的证书文件路径。
        path: PathBuf,
    },

    /// 私钥 PEM 语法损坏（`tlsKeyFile` 字段错误）。
    #[error("TLS 私钥文件 {path} 不是有效的 PEM: {reason}")]
    InvalidPrivateKeyPem {
        /// 出错的私钥文件路径。
        path: PathBuf,
        /// PEM 解析器给出的原因（不含私钥内容）。
        reason: String,
    },

    /// 私钥文件不含任何受支持的私钥区块（PKCS#8 / PKCS#1 / SEC1）（`tlsKeyFile` 字段错误）。
    #[error("TLS 私钥文件 {path} 不包含任何受支持的私钥（应为 PKCS#8、PKCS#1 或 SEC1 PEM）")]
    NoPrivateKey {
        /// 出错的私钥文件路径。
        path: PathBuf,
    },

    /// rustls 拒绝了证书链或证书与私钥的组合（不配对、证书 DER 非法、私钥类型不受支持等）。
    ///
    /// 证书与私钥的配对关系只有 rustls 能判定，因此不细分到单个字段；控制面可同时标注
    /// `tlsCertFile` 与 `tlsKeyFile`。
    #[error("TLS 证书或私钥无效，或二者不匹配: {reason}")]
    InvalidMaterial {
        /// rustls 给出的原因（不含私钥内容）。
        reason: String,
    },

    /// 已存在的自动自签材料（默认 `<dataDir>/tls/self-signed.crt|key`）无效或不匹配。
    ///
    /// 仅在“未配置 PEM、两个自签文件都已存在但校验失败”时返回；不会覆盖文件。错误文本在
    /// 原始原因之外附带恢复指引：确认文件来源，或**同时删除** `cert_path` 与 `key_path`
    /// 后重试以重新生成。配置的 PEM 证书/私钥错误不会包装为本变体（保持
    /// [`validate_server_tls_pair`](crate::validate_server_tls_pair) 的字段错误映射）。
    #[error(
        "自签 TLS 材料无效或不匹配（证书 {cert_path}，私钥 {key_path}）: {reason}；请确认这两个文件的来源，或同时删除这两个文件后重试以重新生成自签材料（不会自动覆盖已有文件）"
    )]
    InvalidSelfSigned {
        /// 已存在的自签证书文件路径。
        cert_path: PathBuf,
        /// 已存在的自签私钥文件路径。
        key_path: PathBuf,
        /// 原始校验错误的显示文本（仅路径/原因，不含 PEM 或私钥内容）。
        reason: String,
    },

    /// 自动自签材料只存在其中一个文件。为避免覆盖已有文件，本 crate 不会补写或重建另一个，
    /// 而是报错交由运维恢复成对文件或同时删除后重试。
    #[error(
        "自签 TLS 文件不完整：{existing} 已存在而 {missing} 缺失；为避免覆盖已有材料拒绝生成，请恢复成对文件或同时删除两者后重试"
    )]
    PartialSelfSigned {
        /// 已存在的那个文件。
        existing: PathBuf,
        /// 缺失的那个文件。
        missing: PathBuf,
    },

    /// 创建 `<dataDir>/tls` 目录失败。
    #[error("无法创建自签 TLS 目录 {path}: {source}")]
    CreateTlsDirectory {
        /// 待创建的目录。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: io::Error,
    },

    /// 生成自签证书或密钥失败（rcgen / ring 内部错误）。
    #[error("生成自签 TLS 材料失败: {reason}")]
    SelfSignedGeneration {
        /// rcgen 给出的原因。
        reason: String,
    },

    /// 写入自签文件失败（含目标文件在生成期间被其他进程抢先创建的情况，此时绝不覆盖）。
    #[error("写入自签 TLS 文件 {path} 失败: {source}")]
    WriteSelfSigned {
        /// 写入失败的路径。
        path: PathBuf,
        /// 底层 I/O 错误（如 `AlreadyExists` / `PermissionDenied`）。
        #[source]
        source: io::Error,
    },

    /// 服务端 `rustls::ServerConfig` 构建失败（协议版本与 provider 不匹配等内部配置错误）。
    #[error("构建服务端 TLS 配置失败: {reason}")]
    InvalidServerConfig {
        /// rustls 给出的原因。
        reason: String,
    },

    /// `server_host` / `target_host` 既不是合法 DNS 名也不是 IP 地址，无法用于 SNI 与主机名校验。
    #[error("主机名 {host:?} 不能用作 TLS 服务器名（既不是合法 DNS 名也不是 IP 地址）: {reason}")]
    InvalidServerName {
        /// 调用方传入的原始文本（已去除首尾空白）。
        host: String,
        /// 底层解析错误描述。
        reason: String,
    },

    /// 默认信任源（操作系统根证书库）没有加载到任何可用根证书。
    #[error("无法加载系统根证书作为 TLS 信任锚: {reason}")]
    NativeRootsUnavailable {
        /// 平台证书库返回的错误摘要。
        reason: String,
    },

    /// 无法读取自定义 CA 文件（`--tls-ca`）。
    #[error("无法读取自定义 CA 文件 {path}: {source}")]
    ReadCaFile {
        /// CA 文件路径。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: io::Error,
    },

    /// 自定义 CA 文件 PEM 非法，或其中的证书无法作为信任锚加入根证书库（仅接受 PEM）。
    #[error("自定义 CA 文件 {path} 不是有效的受信任证书: {reason}")]
    InvalidCaPem {
        /// CA 文件路径。
        path: PathBuf,
        /// PEM 解析或根证书库给出的原因。
        reason: String,
    },

    /// 自定义 CA 文件可读但不含任何证书区块。
    #[error("自定义 CA 文件 {path} 不包含任何 PEM 证书")]
    NoCaCertificates {
        /// CA 文件路径。
        path: PathBuf,
    },

    /// 客户端 `rustls::ClientConfig` 构建失败（协议版本与 provider 不匹配等内部配置错误）。
    #[error("构建客户端 TLS 配置失败: {reason}")]
    InvalidClientConfig {
        /// rustls 给出的原因。
        reason: String,
    },
}
