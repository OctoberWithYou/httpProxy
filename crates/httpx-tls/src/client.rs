//! 客户端与目标侧 TLS 配置：信任根选择、主机名校验、显式 `insecure` 危险校验器。
//!
//! # 安全默认值
//! - [`build_client_tls_connector`] 与 [`build_target_tls_config`] 默认（`insecure = false`）
//!   都使用操作系统根证书库（`rustls-native-certs`）校验服务器证书链，并由 rustls 在握手时
//!   校验证书有效期、EKU 与主机名（DNS SAN 或 IP SAN）。
//! - 客户端连接器传入 `tls_ca` 时，以该 PEM 文件中的全部证书作为信任锚并**替换**系统根，
//!   仍然校验证书链、有效期与主机名；文件不可读、PEM 损坏、不含证书或 DER 无效都返回错误。
//! - 只有调用方显式传入 `insecure = true` 才启用内部的危险校验器 `InsecureServerVerifier`：跳过证书链、
//!   主机名与有效期校验（用于自签证书的测试/受控环境）。握手签名仍由 ring 校验，因此
//!   对端仍须持有与所出示证书匹配的私钥。`insecure = true` 时不加载任何信任根（忽略
//!   `tls_ca`，不访问系统证书库）。
//! - 不要求客户端证书（无 mTLS）；协议版本与全项目一致：TLS 1.3 / TLS 1.2。两个配置都显式
//!   启用有界的内存会话恢复缓存（`Resumption::in_memory_sessions(256)`），同一进程复用的
//!   connector/config 可在重连时恢复 TLS 会话（配合客户端周期重连）；无客户端证书、无 PSK 外部配置。
//! - 隧道客户端连接器（[`build_client_tls_connector`]）声明 ALPN `h2`/`http/1.1`（仅降低 TLS
//!   指纹特征；应用层仍是 HPX3 自定义协议，不做 HTTP/2）；目标侧配置保持 ALPN `http/1.1`。
//!
//! # 主机名与 SNI
//! rustls 的主机名校验发生在握手时：调用方须把 `server_host` / `target_host` 交给
//! [`server_name`] 生成 `ServerName`，再调用 `TlsConnector::connect(name, stream)`（或等价的
//! `TlsStream::connect`）。本模块的两个配置构建函数也会先校验主机名语法，使非法主机名在
//! 配置阶段就失败；`build_target_tls_config` 返回的 `ClientConfig` 本身不绑定主机名，
//! 校验的是握手时传入的 `ServerName`，因此 `httpx-tunnel::forward` 必须用 `target_host`
//! 经 [`server_name`] 构造的同一个名字发起握手。

use std::fs::File;
use std::io::BufReader;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::Resumption;
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, RootCertStore, SignatureScheme,
};
use tokio_rustls::TlsConnector;

use crate::error::TlsError;
use crate::{ring_provider, PROTOCOL_VERSIONS, SESSION_CACHE_CAPACITY, TUNNEL_ALPN_PROTOCOLS};

/// 目标侧 HTTPS 唯一声明的 ALPN 协议（`httpx-tunnel::forward` 使用 hyper HTTP/1.1）。
const TARGET_ALPN: &[u8] = b"http/1.1";

/// 把 `server_host` / `target_host` 解析为用于 SNI 与主机名校验的 [`ServerName`]。
///
/// 规则：
/// - 去除首尾 ASCII 空白；
/// - `[...]` 包裹且内部是合法 IP（典型为带方括号的 IPv6，如 `[::1]`）时去掉方括号后按 IP
///   处理；
/// - 其余按 rustls 规则解析：合法 DNS 名（大小写不敏感，末尾单个 `.` 会被规范化掉）或 IP
///   字面量（IPv4/IPv6，如 `127.0.0.1`、`::1`）。IP 字面量会得到 `ServerName::IpAddress`，
///   从而按证书的 IP SAN 校验；DNS 名得到 `ServerName::DnsName`，按 DNS SAN 校验。
///
/// # 错误
/// 空串或既不是合法 DNS 名也不是 IP 地址时返回 [`TlsError::InvalidServerName`]。
pub fn server_name(host: &str) -> Result<ServerName<'static>, TlsError> {
    let trimmed = host.trim();
    if let Some(inner) = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        if let Ok(ip) = inner.parse::<IpAddr>() {
            return Ok(ServerName::IpAddress(ip.into()));
        }
    }
    ServerName::try_from(trimmed.to_owned()).map_err(|err| TlsError::InvalidServerName {
        host: trimmed.to_owned(),
        reason: err.to_string(),
    })
}

/// 构建 `httpx-client` 连接隧道端口所用的 TLS connector。
///
/// # 参数
/// - `server_host`：`--server-host` 的值；此处仅校验其能否作为 TLS 服务器名（失败即返回
///   [`TlsError::InvalidServerName`]）。握手时请用 `server_name(server_host)?` 作为
///   `TlsConnector::connect` 的第一个参数。
/// - `tls_ca`：`--tls-ca` 的可选 PEM 文件路径。`Some` 时其中所有证书成为唯一信任锚
///   （替换系统根），仍校验链、有效期与主机名；`None` 时使用操作系统根证书库。
/// - `insecure`：仅显式 `true` 时启用跳过证书链/主机名/有效期校验的危险校验器，并忽略
///   `tls_ca`（不读取该文件、不访问系统证书库）。
///
/// # 错误
/// 主机名非法、系统根证书库为空、自定义 CA 文件读取/PEM/DER 无效或配置构建失败时返回
/// [`TlsError`]。返回的 connector 可重复用于多次连接。
pub fn build_client_tls_connector(
    server_host: &str,
    tls_ca: Option<&Path>,
    insecure: bool,
) -> Result<TlsConnector, TlsError> {
    // 配置阶段先校验主机名：即使尚未发起连接，非法 --server-host 也会立即得到明确错误。
    let _validated_host = server_name(server_host)?;
    let mut config = if insecure {
        insecure_client_config()?
    } else {
        let roots = match tls_ca {
            Some(path) => load_custom_roots(path)?,
            None => load_native_roots()?,
        };
        verified_client_config(roots)?
    };
    // 仅用于降低 TLS 指纹特征：声明常见浏览器 ALPN；应用层仍是 HPX3 自定义协议。
    config.alpn_protocols = TUNNEL_ALPN_PROTOCOLS
        .iter()
        .map(|protocol| protocol.to_vec())
        .collect();
    Ok(TlsConnector::from(Arc::new(config)))
}

/// 构建 `httpx-tunnel::forward` 连接 HTTPS 目标所用的 rustls 客户端配置。
///
/// # 参数
/// - `target_host`：实例的 `targetHost`；此处校验其能否作为 TLS 服务器名（失败即返回
///   [`TlsError::InvalidServerName`]）。返回的 `ClientConfig` 不记录主机名：调用方握手时必须
///   传入 `server_name(target_host)?` 作为 `ServerName`，rustls 才会按该名字校验证书 SAN。
/// - `insecure`：对应实例的 `targetTlsInsecure`。`false` 使用系统根校验链、有效期与主机名；
///   仅显式 `true` 时使用危险校验器跳过上述校验。
///
/// 返回值已设置 `alpn_protocols = ["http/1.1"]`（hyper HTTP/1.1 转发）。系统根不可用或主机名
/// 非法时返回 [`TlsError`]。目标侧始终使用系统根，不支持自定义 CA（与 architecture §9.6
/// 一致）；`insecure = true` 时不访问系统证书库。
pub fn build_target_tls_config(
    target_host: &str,
    insecure: bool,
) -> Result<ClientConfig, TlsError> {
    let _validated_host = server_name(target_host)?;
    let mut config = if insecure {
        insecure_client_config()?
    } else {
        verified_client_config(load_native_roots()?)?
    };
    config.alpn_protocols = vec![TARGET_ALPN.to_vec()];
    Ok(config)
}

/// 使用给定信任根构建校验型 `ClientConfig`（ring provider，TLS 1.3/1.2，无客户端证书）。
fn verified_client_config(roots: RootCertStore) -> Result<ClientConfig, TlsError> {
    let builder = ClientConfig::builder_with_provider(ring_provider())
        .with_protocol_versions(PROTOCOL_VERSIONS)
        .map_err(|err| TlsError::InvalidClientConfig {
            reason: err.to_string(),
        })?;
    Ok(with_resumption(
        builder.with_root_certificates(roots).with_no_client_auth(),
    ))
}

/// 使用 [`InsecureServerVerifier`] 构建跳过证书校验的 `ClientConfig`。
fn insecure_client_config() -> Result<ClientConfig, TlsError> {
    let provider = ring_provider();
    let verifier = Arc::new(InsecureServerVerifier::new(Arc::clone(&provider)));
    let builder = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(PROTOCOL_VERSIONS)
        .map_err(|err| TlsError::InvalidClientConfig {
            reason: err.to_string(),
        })?;
    Ok(with_resumption(
        builder
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth(),
    ))
}

/// 显式启用有界内存会话恢复缓存（容量 256）：同一 `ClientConfig`/connector 多次连接（例如
/// 客户端周期重连）可恢复此前协商的 TLS 会话；仅内存、进程重启后自然失效。
fn with_resumption(mut config: ClientConfig) -> ClientConfig {
    config.resumption = Resumption::in_memory_sessions(SESSION_CACHE_CAPACITY);
    config
}

/// 加载操作系统根证书库并尽可能多地加入可用根证书。
///
/// 平台证书库可能包含 rustls/webpki 不接受的条目（例如旧式或语法不规范的证书），这些条目
/// 被忽略；只要至少有一个可用根证书即成功。一个都加载不到时返回
/// [`TlsError::NativeRootsUnavailable`]，并附带平台返回的错误摘要（如有）。
fn load_native_roots() -> Result<RootCertStore, TlsError> {
    let loaded = rustls_native_certs::load_native_certs();
    let mut roots = RootCertStore::empty();
    let (added, _ignored) = roots.add_parsable_certificates(loaded.certs);
    if added == 0 {
        let reason = if loaded.errors.is_empty() {
            "系统证书库中没有可用的根证书".to_owned()
        } else {
            loaded
                .errors
                .iter()
                .map(|err| err.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        };
        return Err(TlsError::NativeRootsUnavailable { reason });
    }
    Ok(roots)
}

/// 加载自定义 CA PEM 文件：其中每个 `CERTIFICATE` 区块都必须可解析为受信任根证书。
///
/// 与系统根不同，对显式指定的 CA 文件采取严格策略：任一区块 PEM 损坏或 DER 无法作为信任锚
/// 都整体失败，避免“部分 CA 生效”的静默降级。空文件/仅含其它 PEM 区块报
/// [`TlsError::NoCaCertificates`]。
fn load_custom_roots(path: &Path) -> Result<RootCertStore, TlsError> {
    let file = File::open(path).map_err(|source| TlsError::ReadCaFile {
        path: path.to_path_buf(),
        source,
    })?;
    let mut reader = BufReader::new(file);
    let mut roots = RootCertStore::empty();
    let mut count = 0usize;
    for item in rustls_pemfile::certs(&mut reader) {
        let cert = item.map_err(|err| TlsError::InvalidCaPem {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
        roots.add(cert).map_err(|err| TlsError::InvalidCaPem {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
        count += 1;
    }
    if count == 0 {
        return Err(TlsError::NoCaCertificates {
            path: path.to_path_buf(),
        });
    }
    Ok(roots)
}

/// 仅在调用方显式要求 `insecure` 时使用的危险证书校验器。
///
/// `verify_server_cert` 无条件返回成功（跳过证书链、主机名与有效期校验）；握手签名校验
/// 仍复用 ring provider 的算法表与 rustls 的 `verify_tls12_signature` /
/// `verify_tls13_signature`，因此不会接受无法证明持有证书私钥的对端。
#[derive(Debug)]
struct InsecureServerVerifier {
    /// ring 加密提供者，仅使用其 `signature_verification_algorithms`。
    provider: Arc<CryptoProvider>,
}

impl InsecureServerVerifier {
    /// 基于已构造的 ring provider 创建校验器。
    fn new(provider: Arc<CryptoProvider>) -> Self {
        Self { provider }
    }
}

impl ServerCertVerifier for InsecureServerVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
