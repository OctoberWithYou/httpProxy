//! 服务端 TLS 材料：PEM 加载/校验、自签生成与复用、`TlsAcceptor` 构建。
//!
//! # 行为约定（architecture K-05、config.md §3/§8、WBS WP-02）
//! - 配置了 `tlsCertFile` 与 `tlsKeyFile`（均 `Some`）时：相对路径按 `dataDir` 展开、绝对路径
//!   原样使用；只读加载 PEM 证书链（叶证书在前）与私钥（PKCS#8 / PKCS#1 / SEC1），并用
//!   rustls 校验二者配对；任何失败都返回错误且不写任何文件。
//! - 两者均为 `None` 时：使用 `<dataDir>/tls/self-signed.crt` 与
//!   `<dataDir>/tls/self-signed.key`。两个文件都不存在才生成：密钥固定 **ECDSA P-256**
//!   （rcgen ring 后端），私钥为 PKCS#8 PEM，SAN 为 `DNS:localhost`、`IP:127.0.0.1`、
//!   `IP:::1`，有效期 **3650 天**——`notBefore` = 生成时 UTC 回拨 5 分钟（容忍本机与校验端
//!   的小量时钟偏差），`notAfter` = 生成时 UTC + 3650 天（显式设置，不使用 rcgen 默认的
//!   1975..4096 年）。已存在则只校验复用（不重写）；只存在其一 → [`TlsError::PartialSelfSigned`]，
//!   PEM 损坏 → 解析错误，证书与私钥不配对 → [`TlsError::InvalidMaterial`]，均**绝不覆盖**。
//!   两个自签文件都已存在但校验失败时统一包装为 [`TlsError::InvalidSelfSigned`]：保留原始
//!   原因并提示运维确认文件来源，或**同时删除两个自签文件后重试以重新生成**。
//! - 只配置其中一个路径属于调用方校验缺口，这里返回 [`TlsError::IncompletePair`] 兜底。
//! - 生成的 acceptor 使用 ring provider、仅 TLS 1.3/1.2、不要求客户端证书；为管理入口/代理
//!   入口（HTTP/1.1）与隧道端口分别提供 acceptor：`acceptor` 不协商 ALPN，`tunnel_acceptor`
//!   声明 ALPN `h2`/`http/1.1`（仅降低 TLS 指纹特征，应用层仍是 HPX3）并显式启用有界的内存
//!   会话恢复存储（供客户端周期重连走 session resumption）。两者可廉价克隆共享。
//!
//! # 私钥保护
//! 私钥 PEM 字节只在本模块内用于构建 rustls 配置，不写入错误消息或公开结构；磁盘上
//! Unix 以 `0600` 创建私钥文件，Windows 依赖 `dataDir` 的 ACL（architecture §5.5）。
//! 文件写入使用 `create_new`，因此并发生成或已存在文件都不会被覆盖。

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ServerConfig, ServerSessionMemoryCache};
use tokio_rustls::TlsAcceptor;

use crate::error::TlsError;
use crate::{ring_provider, PROTOCOL_VERSIONS, SESSION_CACHE_CAPACITY, TUNNEL_ALPN_PROTOCOLS};

/// 自签证书的 SAN：与 config.md §8 / R-04 一致（`CertificateParams::new` 自动把可解析为 IP
/// 的条目编码为 iPAddress，其余编码为 dNSName）。
const SELF_SIGNED_SAN: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// 自签证书的 Subject Common Name（仅便于识别；主机名校验只看 SAN）。
const SELF_SIGNED_COMMON_NAME: &str = "httpx self-signed";

/// `<dataDir>` 下保存 TLS 材料的子目录名。
const TLS_DIR_NAME: &str = "tls";
/// 自签证书文件名。
const SELF_SIGNED_CERT_FILE: &str = "self-signed.crt";
/// 自签私钥文件名。
const SELF_SIGNED_KEY_FILE: &str = "self-signed.key";
/// 自签证书有效期（天）：`notAfter = 生成时 UTC + 3650 天`（config.md §8）。
const SELF_SIGNED_VALIDITY_DAYS: i64 = 3650;
/// `notBefore` 相对生成时刻回拨的分钟数，仅用于容忍小量时钟偏差。
const SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES: i64 = 5;

/// 已加载并校验的服务端 TLS 材料。
///
/// 由 [`load_or_generate_server_tls`] 返回；`acceptor` 可在多个监听面之间克隆共享，
/// `cert_path` / `key_path` 仅供日志与诊断展示（只含路径，不含内容）。
#[derive(Clone)]
pub struct ServerTlsMaterial {
    /// 管理入口与代理入口（HTTP/1.1 HTTPS 服务）使用的 acceptor：ring provider、仅 TLS 1.3/1.2、
    /// 不要求客户端证书、**不协商 ALPN**（避免 HTTP/1.1 服务被浏览器协商成 h2）。
    pub acceptor: TlsAcceptor,
    /// 隧道端口使用的 acceptor：证书/密钥与 `acceptor` 相同，但声明 ALPN `h2`/`http/1.1`
    /// （仅降低 TLS 指纹特征，应用层仍是 HPX3），并显式启用有界的内存会话恢复存储
    /// （`ServerSessionMemoryCache`，容量 256），所有实例监听共享同一份会话缓存。
    pub tunnel_acceptor: TlsAcceptor,
    /// 证书 PEM 的实际来源路径：配置证书时是按 `dataDir` 解析后的路径；自签时为
    /// `<dataDir>/tls/self-signed.crt`。
    pub cert_path: PathBuf,
    /// 私钥 PEM 的实际来源路径（说明同 `cert_path`）。
    pub key_path: PathBuf,
    /// 本次调用是否**新生成**了自签材料。复用已有自签文件或使用配置 PEM 时为 `false`。
    pub generated_self_signed: bool,
}

/// 加载服务端 TLS 材料；未配置证书时在 `data_dir/tls/` 生成或复用自签证书。
///
/// # 参数
/// - `cert` / `key`：`tlsCertFile` / `tlsKeyFile` 的原始字符串（`None` 表示未配置）。相对路径
///   相对 `data_dir` 解析（不是进程 cwd）；绝对路径原样使用。空字符串分别报
///   [`TlsError::EmptyCertPath`] / [`TlsError::EmptyKeyPath`]。
/// - `data_dir`：数据目录；仅自签分支会在其下创建 `tls/` 目录并写入自签文件。
///
/// # 行为
/// - `(Some, Some)`：只读加载并校验配置 PEM，返回 `generated_self_signed = false`。
/// - `(None, None)`：两个自签文件都不存在时生成并写入（`generated_self_signed = true`）；
///   都已存在时校验并复用（`false`）；只存在其一时报 [`TlsError::PartialSelfSigned`]；
///   两个都已存在但损坏/不配对时包装为 [`TlsError::InvalidSelfSigned`]（保留原始原因并提示
///   同时删除两文件后重试重新生成），均不覆盖任何已有文件。
/// - `(Some, None)` / `(None, Some)`：报 [`TlsError::IncompletePair`]。
///
/// # 错误
/// 所有 I/O、PEM 解析、rustls 配对校验错误均以 [`TlsError`] 返回；错误消息不含 PEM 内容。
/// 本函数是同步阻塞的文件 I/O，应在启动阶段或阻塞任务中调用，不要在异步热路径上调用。
pub fn load_or_generate_server_tls(
    cert: Option<&str>,
    key: Option<&str>,
    data_dir: &Path,
) -> Result<ServerTlsMaterial, TlsError> {
    match (cert, key) {
        (Some(cert_raw), Some(key_raw)) => {
            let cert_path = resolve_configured_path(cert_raw, data_dir, ConfigField::Certificate)?;
            let key_path = resolve_configured_path(key_raw, data_dir, ConfigField::PrivateKey)?;
            let cert_bytes = read_required(&cert_path, ConfigField::Certificate)?;
            let key_bytes = read_required(&key_path, ConfigField::PrivateKey)?;
            validate_and_build(&cert_bytes, &cert_path, &key_bytes, &key_path, false)
        }
        (None, None) => load_or_generate_self_signed(data_dir),
        (Some(_), None) => Err(TlsError::IncompletePair {
            cert_configured: true,
            key_configured: false,
        }),
        (None, Some(_)) => Err(TlsError::IncompletePair {
            cert_configured: false,
            key_configured: true,
        }),
    }
}

/// 校验一对配置的 PEM 证书/私钥路径，**只读、不落盘**（不创建目录、不写任何文件）。
///
/// 供控制面在保存 `tlsCertFile` / `tlsKeyFile` 配置前调用：路径解析规则与
/// [`load_or_generate_server_tls`] 相同（相对路径相对 `data_dir`，绝对路径原样），并执行与
/// 启动加载完全相同的 PEM 解析与 rustls 配对校验。成功返回 `Ok(())`；失败时可按
/// [`TlsError`] 变体定位到 `tlsCertFile` 或 `tlsKeyFile` 字段（配对/材料错误同时涉及两者）。
pub fn validate_server_tls_pair(cert: &str, key: &str, data_dir: &Path) -> Result<(), TlsError> {
    let cert_path = resolve_configured_path(cert, data_dir, ConfigField::Certificate)?;
    let key_path = resolve_configured_path(key, data_dir, ConfigField::PrivateKey)?;
    let cert_bytes = read_required(&cert_path, ConfigField::Certificate)?;
    let key_bytes = read_required(&key_path, ConfigField::PrivateKey)?;
    // 复用与启动加载完全相同的解析/配对路径，保证“保存时校验通过”等价于“重启时可加载”。
    validate_and_build(&cert_bytes, &cert_path, &key_bytes, &key_path, false).map(|_| ())
}

/// 自签分支：读取/生成 `<dataDir>/tls/self-signed.{crt,key}` 并返回材料。
fn load_or_generate_self_signed(data_dir: &Path) -> Result<ServerTlsMaterial, TlsError> {
    let tls_dir = data_dir.join(TLS_DIR_NAME);
    let cert_path = tls_dir.join(SELF_SIGNED_CERT_FILE);
    let key_path = tls_dir.join(SELF_SIGNED_KEY_FILE);

    let cert_bytes = read_or_not_found(&cert_path, ConfigField::Certificate)?;
    let key_bytes = read_or_not_found(&key_path, ConfigField::PrivateKey)?;

    let generated_self_signed = match (cert_bytes, key_bytes) {
        (Some(cert_bytes), Some(key_bytes)) => {
            // 两个文件都已存在：只校验并复用，不重写、不刷新 mtime。失败时包装为
            // InvalidSelfSigned：保留原始原因（已确认不含 PEM 内容），并附带“同时删除两文件
            // 后重试重新生成”的恢复指引；绝不覆盖或自动重建已有文件。
            return validate_and_build(&cert_bytes, &cert_path, &key_bytes, &key_path, false)
                .map_err(|err| TlsError::InvalidSelfSigned {
                    cert_path: cert_path.clone(),
                    key_path: key_path.clone(),
                    reason: err.to_string(),
                });
        }
        // 残缺的自签对：补写缺失文件会破坏“已存在文件不覆盖”，因此拒绝并提示人工处理。
        (Some(_), None) => {
            return Err(TlsError::PartialSelfSigned {
                existing: cert_path,
                missing: key_path,
            });
        }
        (None, Some(_)) => {
            return Err(TlsError::PartialSelfSigned {
                existing: key_path,
                missing: cert_path,
            });
        }
        (None, None) => {
            generate_and_store_self_signed(&tls_dir, &cert_path, &key_path)?;
            true
        }
    };

    // 从磁盘回读刚写入的材料再校验，确保返回的 acceptor 与落盘 PEM 完全一致。
    let cert_bytes = read_required(&cert_path, ConfigField::Certificate)?;
    let key_bytes = read_required(&key_path, ConfigField::PrivateKey)?;
    validate_and_build(
        &cert_bytes,
        &cert_path,
        &key_bytes,
        &key_path,
        generated_self_signed,
    )
}

/// 解析路径、解析 PEM、构建 rustls 配置并包装为 [`ServerTlsMaterial`]。
fn validate_and_build(
    cert_bytes: &[u8],
    cert_path: &Path,
    key_bytes: &[u8],
    key_path: &Path,
    generated_self_signed: bool,
) -> Result<ServerTlsMaterial, TlsError> {
    let cert_chain = parse_certificates(cert_bytes, cert_path)?;
    let key_der = parse_private_key(key_bytes, key_path)?;
    // 管理/代理入口保持默认（无 ALPN）；隧道入口使用独立配置声明 ALPN 并启用会话恢复。
    let tunnel_config = build_server_config(cert_chain.clone(), key_der.clone_key(), true)?;
    let config = build_server_config(cert_chain, key_der, false)?;
    Ok(ServerTlsMaterial {
        acceptor: TlsAcceptor::from(Arc::new(config)),
        tunnel_acceptor: TlsAcceptor::from(Arc::new(tunnel_config)),
        cert_path: cert_path.to_path_buf(),
        key_path: key_path.to_path_buf(),
        generated_self_signed,
    })
}

/// 以 ring provider + TLS 1.3/1.2 + 无客户端认证构建 `ServerConfig`。
///
/// `with_single_cert` 同时校验证书 DER/链可用性与私钥配对关系；失败归为
/// [`TlsError::InvalidMaterial`]。
/// - `tunnel == false`（管理/代理入口）：保持 rustls 默认，`alpn_protocols` 为空（不协商 ALPN）。
/// - `tunnel == true`（隧道入口）：声明 [`TUNNEL_ALPN_PROTOCOLS`]（`h2`/`http/1.1`），并显式
///   启用容量 [`SESSION_CACHE_CAPACITY`] 的 `ServerSessionMemoryCache` 与 TLS 1.3 tickets，
///   支持客户端周期重连后的会话恢复（同一 `ServerConfig` 的所有连接共享该内存缓存）。
fn build_server_config(
    cert_chain: Vec<CertificateDer<'static>>,
    key_der: PrivateKeyDer<'static>,
    tunnel: bool,
) -> Result<ServerConfig, TlsError> {
    let builder = ServerConfig::builder_with_provider(ring_provider())
        .with_protocol_versions(PROTOCOL_VERSIONS)
        .map_err(|err| TlsError::InvalidServerConfig {
            reason: err.to_string(),
        })?;
    let mut config = builder
        .with_no_client_auth()
        .with_single_cert(cert_chain, key_der)
        .map_err(|err| TlsError::InvalidMaterial {
            reason: err.to_string(),
        })?;
    if tunnel {
        config.alpn_protocols = TUNNEL_ALPN_PROTOCOLS
            .iter()
            .map(|protocol| protocol.to_vec())
            .collect();
        // 显式启用有界内存会话存储（rustls std 默认也是内存缓存，这里固定容量并写清楚）；
        // TLS 1.3 默认发送 2 个 NewSessionTicket，供客户端下次重连走 resumption。
        config.session_storage = ServerSessionMemoryCache::new(SESSION_CACHE_CAPACITY);
        config.send_tls13_tickets = 2;
    }
    Ok(config)
}

/// 从 PEM 字节解析证书链（保持文件中的叶→中间顺序）。
fn parse_certificates(bytes: &[u8], path: &Path) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    let mut reader = bytes;
    let mut chain = Vec::new();
    for item in rustls_pemfile::certs(&mut reader) {
        let cert = item.map_err(|err| TlsError::InvalidCertificatePem {
            path: path.to_path_buf(),
            reason: err.to_string(),
        })?;
        chain.push(cert);
    }
    if chain.is_empty() {
        return Err(TlsError::NoCertificates {
            path: path.to_path_buf(),
        });
    }
    Ok(chain)
}

/// 从 PEM 字节解析第一个受支持的私钥（PKCS#8 / PKCS#1 / SEC1）。
fn parse_private_key(bytes: &[u8], path: &Path) -> Result<PrivateKeyDer<'static>, TlsError> {
    let mut reader = bytes;
    match rustls_pemfile::private_key(&mut reader) {
        Ok(Some(key)) => Ok(key),
        Ok(None) => Err(TlsError::NoPrivateKey {
            path: path.to_path_buf(),
        }),
        Err(err) => Err(TlsError::InvalidPrivateKeyPem {
            path: path.to_path_buf(),
            reason: err.to_string(),
        }),
    }
}

/// 生成自签证书/私钥并写入两个尚不存在的文件。
///
/// 固定 ECDSA P-256（rcgen ring 后端）、SAN `DNS:localhost` + `IP:127.0.0.1` + `IP:::1`、
/// 有效期 3650 天（`notBefore = 生成时 UTC - 5 分钟`，`notAfter = 生成时 UTC + 3650 天`）；
/// 私钥以 PKCS#8 PEM 输出并在 Unix 上以 `0600` 创建。
///
/// 先以 `create_new` 写私钥（Unix `0600`），再以 `create_new` 写证书。任何一步失败都会清理
/// 本次已创建的文件，避免留下半个自签对；清理失败不掩盖原始错误（残留文件在下次启动会被
/// [`TlsError::PartialSelfSigned`] 拒绝，且永不被覆盖）。
fn generate_and_store_self_signed(
    tls_dir: &Path,
    cert_path: &Path,
    key_path: &Path,
) -> Result<(), TlsError> {
    fs::create_dir_all(tls_dir).map_err(|source| TlsError::CreateTlsDirectory {
        path: tls_dir.to_path_buf(),
        source,
    })?;

    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(|err| {
        TlsError::SelfSignedGeneration {
            reason: err.to_string(),
        }
    })?;

    // `CertificateParams::new` 把 "localhost" 编码为 dNSName、把两个 IP 字面量编码为 iPAddress。
    let subject_alt_names = SELF_SIGNED_SAN
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let mut params = rcgen::CertificateParams::new(subject_alt_names).map_err(|err| {
        TlsError::SelfSignedGeneration {
            reason: err.to_string(),
        }
    })?;
    let mut distinguished_name = rcgen::DistinguishedName::new();
    distinguished_name.push(rcgen::DnType::CommonName, SELF_SIGNED_COMMON_NAME);
    params.distinguished_name = distinguished_name;

    // 有效期：rcgen 的默认值是 1975-01-01..4096-01-01，必须显式覆盖为 config.md §8 约定的
    // 3650 天。notBefore 回拨 5 分钟以容忍本机与校验端的小量时钟偏差；notAfter = 生成时
    // UTC + 3650 天。`now_utc()` 使用系统时钟，仅影响新生成材料；已有文件复用时不重算。
    let now = time::OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::minutes(SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES);
    params.not_after = now + time::Duration::days(SELF_SIGNED_VALIDITY_DAYS);

    let certificate =
        params
            .self_signed(&key_pair)
            .map_err(|err| TlsError::SelfSignedGeneration {
                reason: err.to_string(),
            })?;

    // 私钥 PEM 为 PKCS#8（"PRIVATE KEY"），与 config.md §2/§8 的 self-signed.key 约定一致。
    let key_pem = key_pair.serialize_pem();
    let cert_pem = certificate.pem();

    write_new_file(key_path, key_pem.as_bytes(), true)?;
    if let Err(err) = write_new_file(cert_path, cert_pem.as_bytes(), false) {
        // 回滚：证书未能写入时删除本次刚创建的私钥，尽量不留下残缺自签对。
        // 删除失败不掩盖原始错误；残留文件下次启动会被拒绝且不会覆盖。
        let _rollback = fs::remove_file(key_path);
        return Err(err);
    }
    Ok(())
}

/// 仅当 `path` 不存在时创建并写入内容；`create_new(true)` 保证绝不覆盖已有文件。
///
/// `private` 为 `true` 时在 Unix 上以 `0600` 创建（含 umask 前的基础权限），Windows 保持
/// 默认继承 `dataDir` ACL。写入或 `sync_all` 失败时尽力删除本次创建的不完整文件。
fn write_new_file(path: &Path, contents: &[u8], private: bool) -> Result<(), TlsError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if private {
            options.mode(0o600);
        }
    }
    #[cfg(not(unix))]
    {
        // Windows 不设置 POSIX 权限位：私钥保护依赖 dataDir 的 ACL（architecture §5.5）。
        let _ = private;
    }

    let mut file = options
        .open(path)
        .map_err(|source| TlsError::WriteSelfSigned {
            path: path.to_path_buf(),
            source,
        })?;
    if let Err(source) = file.write_all(contents).and_then(|()| file.sync_all()) {
        drop(file);
        // 写入中途失败：尽力清理不完整文件，原始 I/O 错误优先返回。
        let _rollback = fs::remove_file(path);
        return Err(TlsError::WriteSelfSigned {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

/// 配置的证书/私钥路径在错误消息中归属的字段。
#[derive(Clone, Copy)]
enum ConfigField {
    Certificate,
    PrivateKey,
}

impl ConfigField {
    /// 空路径错误。
    fn empty_error(self) -> TlsError {
        match self {
            Self::Certificate => TlsError::EmptyCertPath,
            Self::PrivateKey => TlsError::EmptyKeyPath,
        }
    }

    /// 读取失败错误（`NotFound` 之外的 I/O 错误）。
    fn read_error(self, path: &Path, source: io::Error) -> TlsError {
        match self {
            Self::Certificate => TlsError::ReadCertificate {
                path: path.to_path_buf(),
                source,
            },
            Self::PrivateKey => TlsError::ReadPrivateKey {
                path: path.to_path_buf(),
                source,
            },
        }
    }
}

/// 解析配置路径：非空；相对路径按 `dataDir` 展开，绝对路径原样保留。
fn resolve_configured_path(
    raw: &str,
    data_dir: &Path,
    field: ConfigField,
) -> Result<PathBuf, TlsError> {
    if raw.is_empty() {
        return Err(field.empty_error());
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(data_dir.join(path))
    }
}

/// 读取必需文件（配置 PEM 或刚生成的自签文件）。
fn read_required(path: &Path, field: ConfigField) -> Result<Vec<u8>, TlsError> {
    fs::read(path).map_err(|source| field.read_error(path, source))
}

/// 读取可选文件：仅 `NotFound` 视为“不存在”，其它 I/O 错误（权限、目录等）照常上报。
fn read_or_not_found(path: &Path, field: ConfigField) -> Result<Option<Vec<u8>>, TlsError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(field.read_error(path, source)),
    }
}
