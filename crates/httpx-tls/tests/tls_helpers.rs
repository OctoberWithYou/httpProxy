//! `httpx-tls` 集成测试（WP-02）。
//!
//! 测试分四组：
//! 1. 服务端自签材料：生成、SAN/PKCS#8 断言、有效期 3650 天（x509-parser 解析 validity）、
//!    复用不覆盖、残缺/损坏不覆盖、损坏/不配对错误的“同时删除两文件后重试重新生成”恢复指引；
//! 2. 服务端配置 PEM：相对/绝对路径加载、只读校验 `validate_server_tls_pair`、坏材料报错；
//! 3. 客户端连接器：`insecure` 可连自签、默认拒绝自签、自定义 CA 校验链与主机名（DNS/IPv4/IPv6）、
//!    TLS 1.3 与仅 TLS 1.2 客户端均可握手；
//! 4. 目标侧 `ClientConfig`：默认拒绝不值得信任的自签目标，`insecure` 成功并协商 ALPN `http/1.1`。
//!
//! 所有握手都在 `tokio::io::duplex` 内存流上完成，不绑定 TCP 端口、不访问外网；测试 PKI 由
//! `rcgen`（ring 后端）即时生成，不依赖外部证书文件；自签有效期断言基于生成前后采集的 UTC
//! 时刻与容差，不写死日期。

use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use httpx_tls::{
    build_client_tls_connector, build_target_tls_config, init_crypto, load_or_generate_server_tls,
    server_name, validate_server_tls_pair, TlsError,
};
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{
    ClientConfig, ProtocolVersion, RootCertStore, ServerConfig, SupportedProtocolVersion,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use x509_parser::prelude::{FromDer, GeneralName, X509Certificate};

// ───────────────────────────── 通用测试设施 ─────────────────────────────

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// 进程退出时自动清理的临时目录（位于系统临时目录下，不在仓库内）。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "httpx-tls-test-{tag}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // 测试清理尽力而为：失败（例如句柄仍被占用）不影响断言结果。
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// 测试用 PKI：测试 CA 签发的服务端证书链（叶+CA）、其私钥，以及一对无关的自签证书/私钥。
struct TestPki {
    /// 叶证书在前、测试 CA 在后的服务端证书链 PEM。
    leaf_chain_pem: String,
    /// 叶证书对应的 PKCS#8 私钥 PEM。
    leaf_key_pem: String,
    /// 测试 CA 证书 PEM（作为自定义信任锚）。
    ca_cert_pem: String,
    /// 无关的自签证书 PEM（用于不配对/不信任场景）。
    other_cert_pem: String,
    /// 无关自签证书对应的 PKCS#8 私钥 PEM。
    other_key_pem: String,
}

fn distinguished_name(common_name: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common_name);
    name
}

/// 生成测试 PKI（ECDSA P-256，ring 后端）。
fn generate_test_pki() -> TestPki {
    let ca_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("generate CA key");
    let mut ca_params = CertificateParams::new(Vec::new()).expect("CA params");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::CrlSign,
    ];
    ca_params.distinguished_name = distinguished_name("httpx-tls test CA");
    let ca_cert = ca_params.self_signed(&ca_key).expect("self-signed CA");

    let leaf_key =
        KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("generate leaf key");
    let mut leaf_params = CertificateParams::new(vec![
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "::1".to_owned(),
    ])
    .expect("leaf params");
    leaf_params.distinguished_name = distinguished_name("httpx-tls test server");
    leaf_params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let issuer = Issuer::from_params(&ca_params, &ca_key);
    let leaf_cert = leaf_params
        .signed_by(&leaf_key, &issuer)
        .expect("CA-signed leaf certificate");

    let other_key =
        KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("generate other key");
    let other_params =
        CertificateParams::new(vec!["other.example.test".to_owned()]).expect("other params");
    let other_cert = other_params
        .self_signed(&other_key)
        .expect("other self-signed cert");

    TestPki {
        leaf_chain_pem: format!("{}{}", leaf_cert.pem(), ca_cert.pem()),
        leaf_key_pem: leaf_key.serialize_pem(),
        ca_cert_pem: ca_cert.pem(),
        other_cert_pem: other_cert.pem(),
        other_key_pem: other_key.serialize_pem(),
    }
}

/// 测试专用 ring provider。
///
/// 为什么局部允许弃用：rustls 0.23.49 将 `ring::default_provider` 标记为 deprecated（不支持
/// 后量子算法），但项目架构统一使用 ring 且该版本无其它公开构造入口（与 `src/lib.rs` 中
/// `ring_provider_owned` 同一理由）。仅测试用它构造“只允许 TLS 1.2 的客户端”和带 ALPN 的
/// 测试服务端；生产路径全部经 `httpx_tls` 的公开 API 显式绑定 ring。
#[allow(
    deprecated,
    reason = "tests need an explicit ring provider for a TLS1.2-only client and ALPN test server; project architecture mandates ring"
)]
fn test_ring_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// 解析 PEM 中的全部证书（测试辅助）。
fn pem_certs(pem: &str) -> Vec<CertificateDer<'static>> {
    let mut reader = pem.as_bytes();
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .expect("PEM contains only valid certificate blocks")
}

/// 用 PEM 中的证书构造信任根库（测试辅助；每个证书都必须可解析）。
fn roots_from_pem(pem: &str) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    for cert in pem_certs(pem) {
        roots
            .add(cert)
            .expect("test certificate is a valid trust anchor");
    }
    roots
}

/// 测试辅助：按给定信任根与协议版本构造校验型 `ClientConfig`。
fn test_client_config(
    roots: RootCertStore,
    versions: &[&'static SupportedProtocolVersion],
) -> ClientConfig {
    ClientConfig::builder_with_provider(test_ring_provider())
        .with_protocol_versions(versions)
        .expect("ring provider supports the requested TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

/// 测试辅助：用 PKI 的证书链/私钥构造服务端配置，并可选设置 ALPN。
fn test_server_config(pki: &TestPki, alpn: &[&[u8]]) -> ServerConfig {
    let chain = pem_certs(&pki.leaf_chain_pem);
    let mut key_reader = pki.leaf_key_pem.as_bytes();
    let key = rustls_pemfile::private_key(&mut key_reader)
        .expect("parse test private key")
        .expect("test private key present");
    let mut config = ServerConfig::builder_with_provider(test_ring_provider())
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .expect("ring provider supports TLS 1.3/1.2")
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .expect("test certificate and key match");
    config.alpn_protocols = alpn.iter().map(|protocol| protocol.to_vec()).collect();
    config
}

/// 在内存 duplex 流上并发完成一次 TLS 握手；成功时返回（客户端流, 服务端流）。
async fn try_handshake(
    acceptor: &TlsAcceptor,
    connector: &TlsConnector,
    name: ServerName<'static>,
) -> io::Result<(
    tokio_rustls::client::TlsStream<DuplexStream>,
    tokio_rustls::server::TlsStream<DuplexStream>,
)> {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (server_result, client_result) = tokio::join!(
        acceptor.accept(server_io),
        connector.connect(name, client_io)
    );
    match (client_result, server_result) {
        (Ok(client), Ok(server)) => Ok((client, server)),
        // 客户端握手失败是大多数负向用例的期望结果：返回客户端侧错误。
        (Err(err), _) => Err(err),
        // 客户端成功而服务端失败在 TLS 中不应出现；保留为错误以防误判通过。
        (Ok(_), Err(err)) => Err(err),
    }
}

/// 断言握手错误来自 rustls 的证书校验失败（而非网络/协议错误）。
fn assert_certificate_error(err: &io::Error) {
    let rustls_error = err
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    assert!(
        matches!(rustls_error, Some(rustls::Error::InvalidCertificate(_))),
        "expected rustls certificate error, got: {err:?}"
    );
}

/// 断言握手错误是“不受信任的签发者”（未知 CA）。
fn assert_unknown_issuer(err: &io::Error) {
    let rustls_error = err
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    assert!(
        matches!(
            rustls_error,
            Some(rustls::Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer
            ))
        ),
        "expected UnknownIssuer, got: {err:?}"
    );
}

/// 断言错误文本不泄露任何 PEM 内容标记。
fn assert_secret_free(err: &TlsError) {
    let text = err.to_string();
    assert!(
        !text.contains("PRIVATE KEY"),
        "error text must not contain key PEM markers: {text}"
    );
    assert!(
        !text.contains("BEGIN CERTIFICATE"),
        "error text must not contain certificate PEM: {text}"
    );
}

/// 从 `TlsError` 结果中取出错误；`Ok` 视为测试失败。
fn expect_tls_err<T>(result: Result<T, TlsError>, what: &str) -> TlsError {
    match result {
        Err(err) => err,
        Ok(_) => panic!("{what}: expected TlsError, got Ok"),
    }
}

/// 解码 x509-parser 给出的 IP SAN 字节为 `IpAddr`。
fn decode_ip_san(bytes: &[u8]) -> IpAddr {
    match bytes.len() {
        4 => {
            let mut octets = [0u8; 4];
            octets.copy_from_slice(bytes);
            IpAddr::V4(Ipv4Addr::from(octets))
        }
        16 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(bytes);
            IpAddr::V6(Ipv6Addr::from(octets))
        }
        other => panic!("unexpected IP SAN byte length: {other}"),
    }
}

/// 用 x509-parser 独立解析证书并断言 SAN 恰为 `DNS:localhost`、`IP:127.0.0.1`、`IP:::1`。
fn assert_self_signed_sans(cert_pem: &str) {
    let certs = pem_certs(cert_pem);
    assert_eq!(certs.len(), 1, "self-signed PEM must hold one cert");
    let (rest, parsed) =
        X509Certificate::from_der(certs[0].as_ref()).expect("self-signed cert is valid X.509 DER");
    assert!(rest.is_empty(), "no trailing bytes after the certificate");
    let san = parsed
        .subject_alternative_name()
        .expect("SAN extension parses")
        .expect("SAN extension is present");
    let mut dns_names = Vec::new();
    let mut ip_addresses = Vec::new();
    for name in &san.value.general_names {
        match name {
            GeneralName::DNSName(dns) => dns_names.push((*dns).to_owned()),
            GeneralName::IPAddress(bytes) => ip_addresses.push(decode_ip_san(bytes)),
            other => panic!("unexpected SAN entry in self-signed cert: {other:?}"),
        }
    }
    dns_names.sort();
    ip_addresses.sort();
    assert_eq!(dns_names, vec!["localhost".to_owned()]);
    assert_eq!(
        ip_addresses,
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ]
    );
}

/// 用 x509-parser 独立解析自签证书并断言有效期符合 config.md §8 / R-04 的约定：
/// - `notBefore <= 采集时刻 + 5 分钟`（容许小量时钟偏差）；
/// - `notBefore` 约等于生成时刻回拨 5 分钟（不得是 rcgen 默认的 1975 年）；
/// - `notAfter > 采集时刻`，且约等于生成时刻 + 3650 天（不得是默认的 4096 年）；
/// - `notAfter - notBefore` 约等于 3650 天（容许 ±1 天；回拨的 5 分钟包含在内）。
///
/// `captured_before` / `captured_after` 是紧邻生成调用前后采集的 UTC Unix 秒；生成时刻
/// 必位于二者之间。容许 120 秒调度余量，不写死具体日期，避免慢机/时钟微调导致偶发失败。
fn assert_self_signed_validity(cert_pem: &str, captured_before: i64, captured_after: i64) {
    const DAY_SECS: i64 = 86_400;
    const VALIDITY_DAYS: i64 = 3650;
    const NOT_BEFORE_SKEW_SECS: i64 = 5 * 60;
    const SCHEDULING_SLACK_SECS: i64 = 120;

    let certs = pem_certs(cert_pem);
    assert_eq!(certs.len(), 1, "self-signed PEM must hold one cert");
    let (rest, parsed) =
        X509Certificate::from_der(certs[0].as_ref()).expect("self-signed cert is valid X.509 DER");
    assert!(rest.is_empty(), "no trailing bytes after the certificate");
    let validity = parsed.validity();
    let not_before = validity.not_before.timestamp();
    let not_after = validity.not_after.timestamp();

    // ① notBefore 不得晚于“采集时刻 + 5 分钟”（SE 验收口径）。
    assert!(
        not_before <= captured_after + NOT_BEFORE_SKEW_SECS,
        "notBefore ({not_before}) must be <= capture time + 5min ({})",
        captured_after + NOT_BEFORE_SKEW_SECS
    );
    // ② notBefore 必须确实回拨约 5 分钟（rcgen 默认的 1975-01-01 会在此失败）。
    assert!(
        not_before >= captured_before - NOT_BEFORE_SKEW_SECS - SCHEDULING_SLACK_SECS,
        "notBefore ({not_before}) is too far in the past; captured_before={captured_before}, expected generation time - 5min"
    );
    assert!(
        not_before <= captured_after - NOT_BEFORE_SKEW_SECS + SCHEDULING_SLACK_SECS,
        "notBefore ({not_before}) must be generation time - 5min; captured_after={captured_after}"
    );
    // ③ notAfter 必须在采集时刻之后，且约等于生成时刻 + 3650 天（4096 年默认值会在此失败）。
    assert!(
        not_after > captured_after,
        "notAfter ({not_after}) must be in the future of capture time {captured_after}"
    );
    let expected_not_after_min = captured_before + VALIDITY_DAYS * DAY_SECS - SCHEDULING_SLACK_SECS;
    let expected_not_after_max = captured_after + VALIDITY_DAYS * DAY_SECS + SCHEDULING_SLACK_SECS;
    assert!(
        (expected_not_after_min..=expected_not_after_max).contains(&not_after),
        "notAfter ({not_after}) must be about generation time + 3650 days (expected {expected_not_after_min}..={expected_not_after_max})"
    );
    // ④ 总跨度 ≈ 3650 天（容许 ±1 天；实际为 3650 天 + 5 分钟回拨）。
    let span = not_after - not_before;
    let nominal_span = VALIDITY_DAYS * DAY_SECS;
    assert!(
        (span - nominal_span).abs() <= DAY_SECS,
        "validity span ({span}s ≈ {:.3} days) must be approximately 3650 days",
        span as f64 / DAY_SECS as f64
    );
    // ⑤ 由 notAfter - 3650 天还原生成时刻，确认 notBefore 恰为生成时刻前 5 分钟（秒级容差）。
    let generated_at = not_after - nominal_span;
    let backdate = generated_at - not_before;
    assert!(
        (backdate - NOT_BEFORE_SKEW_SECS).abs() <= 2,
        "notBefore must be 5 minutes before generation time (backdate={backdate}s)"
    );
    assert!(
        generated_at >= captured_before - SCHEDULING_SLACK_SECS
            && generated_at <= captured_after + SCHEDULING_SLACK_SECS,
        "certificate generation time {generated_at} must lie within [{captured_before}, {captured_after}] ± {SCHEDULING_SLACK_SECS}s"
    );
}

/// 断言自签材料损坏/不配对错误为 [`TlsError::InvalidSelfSigned`]，附带两文件路径与明确的
/// “同时删除两文件后重试重新生成”恢复指引，并且仍然不泄露任何 PEM/私钥内容。
fn assert_self_signed_recovery_guidance(err: &TlsError, cert_path: &Path, key_path: &Path) {
    match err {
        TlsError::InvalidSelfSigned {
            cert_path: reported_cert,
            key_path: reported_key,
            reason,
        } => {
            assert_eq!(reported_cert, cert_path);
            assert_eq!(reported_key, key_path);
            assert!(!reason.is_empty(), "original reason must be preserved");
        }
        other => panic!("expected InvalidSelfSigned, got: {other}"),
    }
    let text = err.to_string();
    assert!(
        text.contains("自签 TLS 材料无效或不匹配"),
        "missing self-signed-material context: {text}"
    );
    assert!(
        text.contains(&cert_path.display().to_string()),
        "guidance must name the certificate file: {text}"
    );
    assert!(
        text.contains(&key_path.display().to_string()),
        "guidance must name the private key file: {text}"
    );
    assert!(
        text.contains("同时删除"),
        "guidance must tell the operator to delete both files: {text}"
    );
    assert!(
        text.contains("重新生成"),
        "guidance must mention regeneration: {text}"
    );
    assert_secret_free(err);
}

// ───────────────────────────── 服务端：自签材料 ─────────────────────────────

#[test]
fn self_signed_generation_sans_pkcs8_and_reuse_without_overwrite() {
    let tmp = TempDir::new("self-signed");
    let data_dir = tmp.path().join("data"); // 故意不预先创建：应当由生成流程创建

    let first = load_or_generate_server_tls(None, None, &data_dir).expect("generate self-signed");
    assert!(first.generated_self_signed, "first call must generate");
    let cert_path = data_dir.join("tls").join("self-signed.crt");
    let key_path = data_dir.join("tls").join("self-signed.key");
    assert_eq!(first.cert_path, cert_path);
    assert_eq!(first.key_path, key_path);

    let cert_bytes_first = fs::read(&cert_path).expect("read generated cert");
    let key_bytes_first = fs::read(&key_path).expect("read generated key");
    let cert_pem = String::from_utf8(cert_bytes_first.clone()).expect("cert PEM is UTF-8");
    let key_pem = String::from_utf8(key_bytes_first.clone()).expect("key PEM is UTF-8");

    // PEM 采用标准换行（rcgen/pem 输出 CRLF，RFC 7468 允许；解析器均接受 CRLF 与 LF）。
    assert!(cert_pem.starts_with("-----BEGIN CERTIFICATE-----"));
    assert!(cert_pem.trim_end().ends_with("-----END CERTIFICATE-----"));
    assert!(
        key_pem.starts_with("-----BEGIN PRIVATE KEY-----"),
        "self-signed private key must be persisted as PKCS#8 PEM"
    );
    assert!(key_pem.trim_end().ends_with("-----END PRIVATE KEY-----"));
    // 证书与私钥各恰有一个 PEM 区块（用 rustls-pemfile 独立解析验证）。
    assert_eq!(pem_certs(&cert_pem).len(), 1);
    assert!(
        rustls_pemfile::private_key(&mut key_pem.as_bytes())
            .expect("key PEM parses")
            .is_some(),
        "self-signed key file must contain a supported private key"
    );
    // 独立 X.509 解析：SAN 恰为 DNS:localhost / IP:127.0.0.1 / IP:::1。
    assert_self_signed_sans(&cert_pem);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&key_path)
            .expect("key metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "private key file must be created with 0600");
    }

    // 第二次调用：两个文件都已存在 → 只校验复用，不覆盖、不重写。
    let second = load_or_generate_server_tls(None, None, &data_dir).expect("reuse self-signed");
    assert!(!second.generated_self_signed, "reuse must not regenerate");
    assert_eq!(second.cert_path, cert_path);
    assert_eq!(second.key_path, key_path);
    assert_eq!(
        fs::read(&cert_path).expect("re-read cert"),
        cert_bytes_first
    );
    assert_eq!(fs::read(&key_path).expect("re-read key"), key_bytes_first);
}

#[test]
fn self_signed_certificate_validity_is_3650_days() {
    let tmp = TempDir::new("validity");
    let data_dir = tmp.path().join("data");

    // 紧邻生成调用前后采集 UTC 时间（Unix 秒）；生成时刻必位于二者之间。
    let captured_before = time::OffsetDateTime::now_utc().unix_timestamp();
    let material =
        load_or_generate_server_tls(None, None, &data_dir).expect("generate self-signed");
    let captured_after = time::OffsetDateTime::now_utc().unix_timestamp();
    assert!(material.generated_self_signed, "first call must generate");

    let cert_pem = fs::read_to_string(&material.cert_path).expect("read generated cert PEM");
    assert_self_signed_validity(&cert_pem, captured_before, captured_after);

    // 第二次调用：已存在且有效 → 只校验复用，不重写文件；证书有效期与字节完全保持不变。
    let cert_bytes_before_reuse = fs::read(&material.cert_path).expect("read cert bytes");
    let key_bytes_before_reuse = fs::read(&material.key_path).expect("read key bytes");
    let reused = load_or_generate_server_tls(None, None, &data_dir).expect("reuse self-signed");
    assert!(!reused.generated_self_signed, "reuse must not regenerate");
    assert_eq!(reused.cert_path, material.cert_path);
    assert_eq!(reused.key_path, material.key_path);
    assert_eq!(
        fs::read(&material.cert_path).expect("re-read cert bytes"),
        cert_bytes_before_reuse,
        "reuse must not rewrite the certificate file"
    );
    assert_eq!(
        fs::read(&material.key_path).expect("re-read key bytes"),
        key_bytes_before_reuse,
        "reuse must not rewrite the private key file"
    );
    assert_eq!(
        fs::read_to_string(&material.cert_path).expect("re-read cert PEM"),
        cert_pem,
        "reused certificate must be byte-identical (validity unchanged)"
    );
    assert_self_signed_validity(&cert_pem, captured_before, captured_after);
}

#[test]
fn partial_self_signed_pair_is_rejected_without_writing() {
    let pki = generate_test_pki();

    // 只有证书文件：拒绝补写私钥，也不覆盖已有证书。
    let tmp_cert_only = TempDir::new("partial-cert");
    let data = tmp_cert_only.path().join("data");
    let tls_dir = data.join("tls");
    fs::create_dir_all(&tls_dir).expect("create tls dir");
    let cert_path = tls_dir.join("self-signed.crt");
    let key_path = tls_dir.join("self-signed.key");
    fs::write(&cert_path, &pki.leaf_chain_pem).expect("write lone cert");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data),
        "cert without key",
    );
    match &err {
        TlsError::PartialSelfSigned { existing, missing } => {
            assert_eq!(existing, &cert_path);
            assert_eq!(missing, &key_path);
        }
        other => panic!("expected PartialSelfSigned, got: {other}"),
    }
    assert_secret_free(&err);
    assert_eq!(
        fs::read_to_string(&cert_path).expect("cert still present"),
        pki.leaf_chain_pem,
        "existing cert must not be overwritten"
    );
    assert!(!key_path.exists(), "missing key must not be created");

    // 只有私钥文件：拒绝补写证书，也不覆盖已有私钥。
    let tmp_key_only = TempDir::new("partial-key");
    let data = tmp_key_only.path().join("data");
    let tls_dir = data.join("tls");
    fs::create_dir_all(&tls_dir).expect("create tls dir");
    let cert_path = tls_dir.join("self-signed.crt");
    let key_path = tls_dir.join("self-signed.key");
    fs::write(&key_path, &pki.leaf_key_pem).expect("write lone key");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data),
        "key without cert",
    );
    match &err {
        TlsError::PartialSelfSigned { existing, missing } => {
            assert_eq!(existing, &key_path);
            assert_eq!(missing, &cert_path);
        }
        other => panic!("expected PartialSelfSigned, got: {other}"),
    }
    assert_secret_free(&err);
    assert_eq!(
        fs::read_to_string(&key_path).expect("key still present"),
        pki.leaf_key_pem,
        "existing key must not be overwritten"
    );
    assert!(!cert_path.exists(), "missing cert must not be created");
}

#[test]
fn damaged_self_signed_material_is_never_overwritten() {
    let tmp = TempDir::new("damaged-self-signed");
    let data_dir = tmp.path().join("data");
    let pki = generate_test_pki();
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    let cert_path = material.cert_path.clone();
    let key_path = material.key_path.clone();
    let original_cert = fs::read(&cert_path).expect("read original cert");
    let original_key = fs::read(&key_path).expect("read original key");

    // 情形 A：证书文件损坏（非 PEM）。
    fs::write(&cert_path, b"corrupted, not a PEM file\n").expect("corrupt cert");
    let corrupted_cert = fs::read(&cert_path).expect("read corrupted cert");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data_dir),
        "corrupted self-signed cert",
    );
    assert_self_signed_recovery_guidance(&err, &cert_path, &key_path);
    assert!(
        err.to_string().contains("不包含任何 PEM 证书"),
        "wrapped error must preserve the underlying reason: {err}"
    );
    assert_eq!(
        fs::read(&cert_path).expect("cert unchanged"),
        corrupted_cert,
        "corrupted cert must not be overwritten or regenerated"
    );
    assert_eq!(
        fs::read(&key_path).expect("key unchanged"),
        original_key,
        "existing key must not be touched when cert validation fails"
    );

    // 情形 B：恢复证书，把私钥换成另一对自签材料的合法私钥（不配对）。
    fs::write(&cert_path, &original_cert).expect("restore cert");
    let other_key_bytes = pki.other_key_pem.as_bytes().to_vec();
    fs::write(&key_path, &other_key_bytes).expect("write mismatched key");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data_dir),
        "mismatched self-signed key",
    );
    assert_self_signed_recovery_guidance(&err, &cert_path, &key_path);
    assert!(
        err.to_string().contains("不匹配"),
        "wrapped error must preserve the underlying mismatch reason: {err}"
    );
    assert_eq!(fs::read(&cert_path).expect("cert unchanged"), original_cert);
    assert_eq!(
        fs::read(&key_path).expect("mismatched key kept"),
        other_key_bytes,
        "mismatched key must not be overwritten with a fresh one"
    );

    // 情形 C：私钥文件 PEM 语法损坏。
    fs::write(
        &key_path,
        b"-----BEGIN PRIVATE KEY-----\n!!!!not-base64!!!!\n-----END PRIVATE KEY-----\n",
    )
    .expect("write malformed key PEM");
    let malformed_key = fs::read(&key_path).expect("read malformed key");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data_dir),
        "malformed self-signed key PEM",
    );
    assert_self_signed_recovery_guidance(&err, &cert_path, &key_path);
    assert!(
        err.to_string().contains("不是有效的 PEM"),
        "wrapped error must preserve the malformed-key reason: {err}"
    );
    assert_eq!(
        fs::read(&key_path).expect("malformed key kept"),
        malformed_key,
        "malformed key PEM must not be replaced"
    );
    assert_eq!(fs::read(&cert_path).expect("cert unchanged"), original_cert);

    // 情形 D：恢复私钥，把证书换成另一张合法证书（与私钥不配对）。
    fs::write(&key_path, &original_key).expect("restore key");
    let other_cert_bytes = pki.other_cert_pem.as_bytes().to_vec();
    fs::write(&cert_path, &other_cert_bytes).expect("write mismatched cert");
    let err = expect_tls_err(
        load_or_generate_server_tls(None, None, &data_dir),
        "mismatched self-signed cert",
    );
    assert_self_signed_recovery_guidance(&err, &cert_path, &key_path);
    assert!(
        err.to_string().contains("不匹配"),
        "wrapped error must preserve the underlying mismatch reason: {err}"
    );
    assert_eq!(
        fs::read(&cert_path).expect("mismatched cert kept"),
        other_cert_bytes,
        "mismatched cert must not be overwritten with a fresh one"
    );
    assert_eq!(fs::read(&key_path).expect("key unchanged"), original_key);
}

// ───────────────────────────── 服务端：配置 PEM ─────────────────────────────

#[test]
fn configured_pair_loads_relative_and_absolute_paths_without_generating_self_signed() {
    let tmp = TempDir::new("configured");
    let pki = generate_test_pki();
    let data_dir = tmp.path().join("data");
    let certs_dir = data_dir.join("certs");
    fs::create_dir_all(&certs_dir).expect("create certs dir");
    fs::write(certs_dir.join("server-chain.pem"), &pki.leaf_chain_pem).expect("write chain");
    fs::write(certs_dir.join("server-key.pem"), &pki.leaf_key_pem).expect("write key");

    // 相对路径：相对 dataDir（不是进程 cwd）。
    let relative = load_or_generate_server_tls(
        Some("certs/server-chain.pem"),
        Some("certs/server-key.pem"),
        &data_dir,
    )
    .expect("load relative configured pair");
    assert!(!relative.generated_self_signed);
    assert_eq!(
        relative.cert_path,
        data_dir.join("certs").join("server-chain.pem")
    );
    assert_eq!(
        relative.key_path,
        data_dir.join("certs").join("server-key.pem")
    );
    assert!(
        !data_dir.join("tls").exists(),
        "configured PEM must not create self-signed files"
    );

    // 绝对路径：原样使用，且不依赖 dataDir 存在（不创建它）。
    let unused_data_dir = tmp.path().join("unused-data-dir");
    let abs_cert = certs_dir.join("server-chain.pem");
    let abs_key = certs_dir.join("server-key.pem");
    let absolute = load_or_generate_server_tls(
        Some(abs_cert.to_str().expect("cert path is UTF-8")),
        Some(abs_key.to_str().expect("key path is UTF-8")),
        &unused_data_dir,
    )
    .expect("load absolute configured pair");
    assert!(!absolute.generated_self_signed);
    assert_eq!(absolute.cert_path, abs_cert);
    assert_eq!(absolute.key_path, abs_key);
    assert!(
        !unused_data_dir.exists(),
        "loading configured absolute paths must not create dataDir"
    );
}

#[test]
fn validate_pair_is_read_only_and_accepts_valid_pair() {
    let tmp = TempDir::new("validate");
    let pki = generate_test_pki();
    let data_dir = tmp.path().join("data");
    let certs_dir = data_dir.join("certs");
    fs::create_dir_all(&certs_dir).expect("create certs dir");
    fs::write(certs_dir.join("server-chain.pem"), &pki.leaf_chain_pem).expect("write chain");
    fs::write(certs_dir.join("server-key.pem"), &pki.leaf_key_pem).expect("write key");
    fs::write(certs_dir.join("other-key.pem"), &pki.other_key_pem).expect("write other key");

    let before = list_files(&data_dir);
    validate_server_tls_pair("certs/server-chain.pem", "certs/server-key.pem", &data_dir)
        .expect("valid configured pair must validate");
    assert_eq!(
        list_files(&data_dir),
        before,
        "validate_server_tls_pair must not create, delete or modify files"
    );
    assert!(!data_dir.join("tls").exists());

    // 绝对路径 + 不存在的 dataDir：只读校验成功且不创建 dataDir。
    let nonexistent_data_dir = tmp.path().join("never-created");
    let abs_cert = certs_dir.join("server-chain.pem");
    let abs_key = certs_dir.join("server-key.pem");
    validate_server_tls_pair(
        abs_cert.to_str().expect("cert path is UTF-8"),
        abs_key.to_str().expect("key path is UTF-8"),
        &nonexistent_data_dir,
    )
    .expect("absolute valid pair validates without dataDir");
    assert!(!nonexistent_data_dir.exists());

    // 合法证书 + 不配对私钥：报 InvalidMaterial，仍不改动任何文件。
    let err = expect_tls_err(
        validate_server_tls_pair("certs/server-chain.pem", "certs/other-key.pem", &data_dir),
        "mismatched pair",
    );
    assert!(
        matches!(err, TlsError::InvalidMaterial { .. }),
        "expected InvalidMaterial, got: {err}"
    );
    assert_secret_free(&err);
    assert_eq!(list_files(&data_dir), before);
}

#[test]
fn incomplete_or_empty_paths_are_rejected() {
    let tmp = TempDir::new("incomplete");
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).expect("create data dir");

    let err = expect_tls_err(
        load_or_generate_server_tls(Some("cert.pem"), None, &data_dir),
        "cert without key",
    );
    assert!(
        matches!(
            err,
            TlsError::IncompletePair {
                cert_configured: true,
                key_configured: false
            }
        ),
        "expected IncompletePair(cert only), got: {err}"
    );

    let err = expect_tls_err(
        load_or_generate_server_tls(None, Some("key.pem"), &data_dir),
        "key without cert",
    );
    assert!(
        matches!(
            err,
            TlsError::IncompletePair {
                cert_configured: false,
                key_configured: true
            }
        ),
        "expected IncompletePair(key only), got: {err}"
    );

    let err = expect_tls_err(
        load_or_generate_server_tls(Some(""), Some("key.pem"), &data_dir),
        "empty cert path",
    );
    assert!(matches!(err, TlsError::EmptyCertPath), "got: {err}");
    let err = expect_tls_err(
        load_or_generate_server_tls(Some("cert.pem"), Some(""), &data_dir),
        "empty key path",
    );
    assert!(matches!(err, TlsError::EmptyKeyPath), "got: {err}");
    let err = expect_tls_err(
        validate_server_tls_pair("", "key.pem", &data_dir),
        "validate empty cert path",
    );
    assert!(matches!(err, TlsError::EmptyCertPath), "got: {err}");
    let err = expect_tls_err(
        validate_server_tls_pair("cert.pem", "", &data_dir),
        "validate empty key path",
    );
    assert!(matches!(err, TlsError::EmptyKeyPath), "got: {err}");

    assert_eq!(
        list_files(&data_dir),
        Vec::<PathBuf>::new(),
        "path/pair errors must not write anything"
    );
}

#[test]
fn missing_files_and_malformed_pem_are_reported() {
    let tmp = TempDir::new("bad-pem");
    let pki = generate_test_pki();
    let data_dir = tmp.path().join("data");
    let certs_dir = data_dir.join("certs");
    fs::create_dir_all(&certs_dir).expect("create certs dir");
    fs::write(certs_dir.join("valid.crt"), &pki.leaf_chain_pem).expect("write valid cert");
    fs::write(certs_dir.join("valid.key"), &pki.leaf_key_pem).expect("write valid key");
    fs::write(certs_dir.join("garbage.crt"), "this is not a PEM file\n").expect("write garbage");
    fs::write(
        certs_dir.join("bad-b64.crt"),
        "-----BEGIN CERTIFICATE-----\n!!!!not-base64!!!!\n-----END CERTIFICATE-----\n",
    )
    .expect("write malformed cert PEM");
    fs::write(certs_dir.join("garbage.key"), "no key here\n").expect("write garbage key");
    fs::write(
        certs_dir.join("bad-b64.key"),
        "-----BEGIN PRIVATE KEY-----\n!!!!not-base64!!!!\n-----END PRIVATE KEY-----\n",
    )
    .expect("write malformed key PEM");
    fs::write(certs_dir.join("empty.key"), "").expect("write empty key");
    // PEM 标签是证书而非私钥：private_key() 不把 CERTIFICATE 当私钥。
    fs::write(certs_dir.join("cert-as.key"), &pki.leaf_chain_pem).expect("write cert as key");

    // 1. 配置的两个文件都不存在：首先报告证书读取失败，且不创建任何文件。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/missing.crt"),
            Some("certs/missing.key"),
            &data_dir,
        ),
        "missing cert and key",
    );
    match &err {
        TlsError::ReadCertificate { path, .. } => {
            assert_eq!(path, &data_dir.join("certs").join("missing.crt"));
        }
        other => panic!("expected ReadCertificate, got: {other}"),
    }
    assert_secret_free(&err);
    assert!(!certs_dir.join("missing.crt").exists());

    // 2. 证书存在且合法、私钥缺失 → ReadPrivateKey（不生成自签或空文件）。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/valid.crt"),
            Some("certs/missing.key"),
            &data_dir,
        ),
        "missing key",
    );
    match &err {
        TlsError::ReadPrivateKey { path, .. } => {
            assert_eq!(path, &data_dir.join("certs").join("missing.key"));
        }
        other => panic!("expected ReadPrivateKey, got: {other}"),
    }
    assert_secret_free(&err);
    assert!(!certs_dir.join("missing.key").exists());
    assert!(!data_dir.join("tls").exists());

    // 3. 证书文件不含任何 PEM 证书 → NoCertificates。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/garbage.crt"),
            Some("certs/valid.key"),
            &data_dir,
        ),
        "garbage cert",
    );
    assert!(
        matches!(err, TlsError::NoCertificates { .. }),
        "expected NoCertificates, got: {err}"
    );
    assert_secret_free(&err);

    // 4. 证书 PEM 语法损坏 → InvalidCertificatePem（带路径与原因）。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/bad-b64.crt"),
            Some("certs/valid.key"),
            &data_dir,
        ),
        "malformed cert PEM",
    );
    match &err {
        TlsError::InvalidCertificatePem { path, reason } => {
            assert_eq!(path, &data_dir.join("certs").join("bad-b64.crt"));
            assert!(!reason.is_empty(), "reason must explain the parse failure");
        }
        other => panic!("expected InvalidCertificatePem, got: {other}"),
    }
    assert_secret_free(&err);

    // 5. 私钥文件不含任何私钥区块（纯文本 / 空文件 / 仅含 CERTIFICATE 区块）→ NoPrivateKey。
    for key_name in ["certs/garbage.key", "certs/empty.key", "certs/cert-as.key"] {
        let err = expect_tls_err(
            load_or_generate_server_tls(Some("certs/valid.crt"), Some(key_name), &data_dir),
            key_name,
        );
        match &err {
            TlsError::NoPrivateKey { path } => {
                assert_eq!(path, &data_dir.join(key_name));
            }
            other => panic!("{key_name}: expected NoPrivateKey, got: {other}"),
        }
        assert_secret_free(&err);
    }

    // 6. 私钥 PEM 语法损坏 → InvalidPrivateKeyPem。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/valid.crt"),
            Some("certs/bad-b64.key"),
            &data_dir,
        ),
        "malformed key PEM",
    );
    match &err {
        TlsError::InvalidPrivateKeyPem { path, reason } => {
            assert_eq!(path, &data_dir.join("certs").join("bad-b64.key"));
            assert!(!reason.is_empty());
        }
        other => panic!("expected InvalidPrivateKeyPem, got: {other}"),
    }
    assert_secret_free(&err);

    // 以上失败均不得写文件或回退到自签材料。
    assert!(!data_dir.join("tls").exists());
    assert!(!data_dir.join("certs").join("missing.key").exists());
    assert_eq!(
        fs::read_to_string(certs_dir.join("valid.crt")).expect("valid cert intact"),
        pki.leaf_chain_pem
    );
}

#[test]
fn mismatched_or_invalid_material_is_reported_without_touching_files() {
    let tmp = TempDir::new("bad-material");
    let pki = generate_test_pki();
    let data_dir = tmp.path().join("data");
    let certs_dir = data_dir.join("certs");
    fs::create_dir_all(&certs_dir).expect("create certs dir");
    fs::write(certs_dir.join("server.crt"), &pki.leaf_chain_pem).expect("write chain");
    fs::write(certs_dir.join("other.key"), &pki.other_key_pem).expect("write other key");
    fs::write(
        certs_dir.join("invalid-der.crt"),
        "-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n",
    )
    .expect("write invalid DER cert");
    fs::write(certs_dir.join("valid.key"), &pki.leaf_key_pem).expect("write valid key");

    let before = list_files(&data_dir);

    // 证书与私钥各自合法但不配对 → InvalidMaterial（加载与只读校验一致）。
    let err = expect_tls_err(
        load_or_generate_server_tls(Some("certs/server.crt"), Some("certs/other.key"), &data_dir),
        "mismatched pair",
    );
    assert!(
        matches!(err, TlsError::InvalidMaterial { .. }),
        "expected InvalidMaterial, got: {err}"
    );
    assert!(!err.to_string().is_empty());
    assert_secret_free(&err);

    let err = expect_tls_err(
        validate_server_tls_pair("certs/server.crt", "certs/other.key", &data_dir),
        "validate mismatched pair",
    );
    assert!(
        matches!(err, TlsError::InvalidMaterial { .. }),
        "expected InvalidMaterial, got: {err}"
    );
    assert_secret_free(&err);

    // PEM 外壳合法（base64 正确）但 DER 不是证书 → rustls 拒绝，归为 InvalidMaterial。
    let err = expect_tls_err(
        load_or_generate_server_tls(
            Some("certs/invalid-der.crt"),
            Some("certs/valid.key"),
            &data_dir,
        ),
        "invalid DER cert",
    );
    assert!(
        matches!(err, TlsError::InvalidMaterial { .. }),
        "expected InvalidMaterial, got: {err}"
    );
    assert_secret_free(&err);

    let err = expect_tls_err(
        validate_server_tls_pair("certs/invalid-der.crt", "certs/valid.key", &data_dir),
        "validate invalid DER cert",
    );
    assert!(
        matches!(err, TlsError::InvalidMaterial { .. }),
        "expected InvalidMaterial, got: {err}"
    );

    assert_eq!(
        list_files(&data_dir),
        before,
        "failed material validation must not touch any file"
    );
    assert!(!data_dir.join("tls").exists());
}

// ───────────────────────────── 客户端：server_name / init_crypto ─────────────────────────────

#[test]
fn server_name_accepts_dns_and_ip_literals_and_rejects_invalid() {
    assert!(matches!(
        server_name("localhost").expect("DNS name"),
        ServerName::DnsName(_)
    ));
    assert!(matches!(
        server_name("  tunnel.example.test  ").expect("trimmed DNS name"),
        ServerName::DnsName(_)
    ));
    // 末尾点：rustls 规范化后与无点形式等价。
    assert_eq!(
        server_name("localhost.").expect("trailing dot"),
        server_name("localhost").expect("plain")
    );

    assert_eq!(
        server_name("127.0.0.1").expect("IPv4 literal"),
        ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into())
    );
    assert_eq!(
        server_name("::1").expect("IPv6 literal"),
        ServerName::IpAddress(IpAddr::V6(Ipv6Addr::LOCALHOST).into())
    );
    // 方括号包裹的 IP 字面量按 IP 处理。
    assert_eq!(
        server_name("[::1]").expect("bracketed IPv6"),
        server_name("::1").expect("plain IPv6")
    );
    assert_eq!(
        server_name(" 127.0.0.1 ").expect("trimmed IPv4"),
        server_name("127.0.0.1").expect("plain IPv4")
    );

    for invalid in [
        "",
        "   ",
        "exa mple.com",
        "bad_host!",
        "[::1",
        "[]",
        "[not-an-ip]",
        "127.0.0.999",
    ] {
        let err = expect_tls_err(server_name(invalid), invalid);
        match &err {
            TlsError::InvalidServerName { host, reason } => {
                assert_eq!(host, invalid.trim());
                assert!(!reason.is_empty());
            }
            other => panic!("{invalid:?}: expected InvalidServerName, got: {other}"),
        }
    }
}

#[test]
fn init_crypto_is_idempotent_and_installs_a_provider() {
    // 可重复调用：第二次 install_default 返回 Err 时保留首个安装者，不 panic、不覆盖。
    init_crypto();
    init_crypto();
    let installed = CryptoProvider::get_default().expect("ring provider must be installed");
    assert!(!installed.cipher_suites.is_empty());
    assert!(!installed.fips(), "ring provider is not a FIPS provider");
}

// ───────────────────────────── 客户端：连接器 ─────────────────────────────

#[tokio::test]
async fn insecure_connector_accepts_self_signed_server_and_skips_hostname() {
    let tmp = TempDir::new("insecure");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");

    let connector =
        build_client_tls_connector("localhost", None, true).expect("insecure connector");

    // 即使 host 与证书 SAN 不匹配，显式 insecure 也跳过主机名校验并完成握手。
    let (mut client, mut server) = try_handshake(
        &material.acceptor,
        &connector,
        server_name("not-in-san.example.test").expect("valid DNS name"),
    )
    .await
    .expect("insecure connector must connect to self-signed server");

    let version = client.get_ref().1.protocol_version();
    assert!(
        matches!(
            version,
            Some(ProtocolVersion::TLSv1_3) | Some(ProtocolVersion::TLSv1_2)
        ),
        "unexpected negotiated version: {version:?}"
    );

    // 握手结果可实际传输数据（证明返回的是可用 TLS 流而非仅完成状态机）。
    client.write_all(b"ping").await.expect("client write");
    client.flush().await.expect("client flush");
    let mut received = [0u8; 4];
    server.read_exact(&mut received).await.expect("server read");
    assert_eq!(&received, b"ping");
    server.write_all(b"pong").await.expect("server write");
    server.flush().await.expect("server flush");
    let mut echoed = [0u8; 4];
    client.read_exact(&mut echoed).await.expect("client read");
    assert_eq!(&echoed, b"pong");
}

#[tokio::test]
async fn default_connector_rejects_untrusted_self_signed_server() {
    let tmp = TempDir::new("default-rejects");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    let connector =
        build_client_tls_connector("localhost", None, false).expect("default connector builds");

    let err = try_handshake(
        &material.acceptor,
        &connector,
        server_name("localhost").expect("valid name"),
    )
    .await
    .expect_err("default connector must reject an untrusted self-signed server");
    assert_certificate_error(&err);
}

#[tokio::test]
async fn custom_ca_validates_chain_and_hostname() {
    let tmp = TempDir::new("custom-ca");
    let pki = generate_test_pki();
    let data_dir = tmp.path().join("data");
    let certs_dir = data_dir.join("certs");
    fs::create_dir_all(&certs_dir).expect("create certs dir");
    fs::write(certs_dir.join("server-chain.pem"), &pki.leaf_chain_pem).expect("write chain");
    fs::write(certs_dir.join("server-key.pem"), &pki.leaf_key_pem).expect("write key");
    fs::write(tmp.path().join("test-ca.pem"), &pki.ca_cert_pem).expect("write CA");
    fs::write(tmp.path().join("other-root.pem"), &pki.other_cert_pem).expect("write other root");
    // 多证书 CA bundle：签发者 CA 与无关根证书放在同一文件，所有证书都作为信任锚载入。
    fs::write(
        tmp.path().join("ca-bundle.pem"),
        format!("{}{}", pki.other_cert_pem, pki.ca_cert_pem),
    )
    .expect("write CA bundle");

    let material = load_or_generate_server_tls(
        Some("certs/server-chain.pem"),
        Some("certs/server-key.pem"),
        &data_dir,
    )
    .expect("load CA-signed configured pair");
    assert!(!material.generated_self_signed);
    let ca_path = tmp.path().join("test-ca.pem");

    let connector = build_client_tls_connector("localhost", Some(&ca_path), false)
        .expect("custom CA connector");

    // DNS SAN：localhost 通过校验；默认协商 TLS 1.3。
    let (client, _server) = try_handshake(
        &material.acceptor,
        &connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("localhost must verify against the custom CA");
    assert_eq!(
        client.get_ref().1.protocol_version(),
        Some(ProtocolVersion::TLSv1_3)
    );

    // IP SAN：127.0.0.1 与 ::1 均通过（证书链由测试 CA 签发）。
    try_handshake(
        &material.acceptor,
        &connector,
        server_name("127.0.0.1").expect("IPv4 name"),
    )
    .await
    .expect("IPv4 SAN 127.0.0.1 must verify");
    try_handshake(
        &material.acceptor,
        &connector,
        server_name("::1").expect("IPv6 name"),
    )
    .await
    .expect("IPv6 SAN ::1 must verify");

    // 主机名不匹配：未列入 SAN 的 DNS 名与 IP 都必须失败（仍校验主机名）。
    let err = try_handshake(
        &material.acceptor,
        &connector,
        server_name("wrong.example.test").expect("valid DNS name"),
    )
    .await
    .expect_err("unlisted DNS name must be rejected");
    assert_certificate_error(&err);

    let err = try_handshake(
        &material.acceptor,
        &connector,
        server_name("127.0.0.2").expect("valid IPv4 name"),
    )
    .await
    .expect_err("unlisted IP address must be rejected");
    assert_certificate_error(&err);

    // tls_ca 替换默认信任根：只信任无关自签证书的连接器不能验证测试 CA 签发的服务端证书。
    let other_root_path = tmp.path().join("other-root.pem");
    let unrelated_connector =
        build_client_tls_connector("localhost", Some(&other_root_path), false)
            .expect("connector trusting an unrelated root");
    let err = try_handshake(
        &material.acceptor,
        &unrelated_connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect_err("a root that did not issue the server chain must be rejected");
    assert_unknown_issuer(&err);

    // 包含多张证书的 CA bundle：其中签发链的 CA 生效，握手成功。
    let bundle_path = tmp.path().join("ca-bundle.pem");
    let bundle_connector = build_client_tls_connector("localhost", Some(&bundle_path), false)
        .expect("connector trusting a multi-certificate CA bundle");
    try_handshake(
        &material.acceptor,
        &bundle_connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("the issuing CA inside a multi-certificate bundle must be trusted");
}

#[tokio::test]
async fn self_signed_material_verifies_with_custom_ca_for_all_sans() {
    let tmp = TempDir::new("self-signed-custom-ca");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    // 自签证书本身可作为自定义信任锚；依次用三个 SAN 名称握手成功。
    let connector = build_client_tls_connector("localhost", Some(&material.cert_path), false)
        .expect("connector trusting the self-signed cert");
    for host in ["localhost", "127.0.0.1", "::1"] {
        try_handshake(
            &material.acceptor,
            &connector,
            server_name(host).expect("valid SAN name"),
        )
        .await
        .unwrap_or_else(|err| panic!("{host} must verify against self-signed cert: {err:?}"));
    }
    // 未列入 SAN 的名称失败。
    let err = try_handshake(
        &material.acceptor,
        &connector,
        server_name("localhost.localdomain").expect("valid DNS name"),
    )
    .await
    .expect_err("unlisted DNS name must fail");
    assert_certificate_error(&err);
}

#[test]
fn invalid_custom_ca_files_are_rejected_and_insecure_ignores_them() {
    let tmp = TempDir::new("bad-ca");
    let missing = tmp.path().join("missing-ca.pem");
    let err = expect_tls_err(
        build_client_tls_connector("localhost", Some(&missing), false),
        "missing CA file",
    );
    match &err {
        TlsError::ReadCaFile { path, .. } => assert_eq!(path, &missing),
        other => panic!("expected ReadCaFile, got: {other}"),
    }

    let empty = tmp.path().join("empty-ca.pem");
    fs::write(&empty, "").expect("write empty CA");
    let err = expect_tls_err(
        build_client_tls_connector("localhost", Some(&empty), false),
        "empty CA file",
    );
    assert!(
        matches!(err, TlsError::NoCaCertificates { .. }),
        "expected NoCaCertificates for empty file, got: {err}"
    );

    let garbage = tmp.path().join("garbage-ca.pem");
    fs::write(&garbage, "not a PEM file at all\n").expect("write garbage CA");
    let err = expect_tls_err(
        build_client_tls_connector("localhost", Some(&garbage), false),
        "garbage CA file",
    );
    assert!(
        matches!(err, TlsError::NoCaCertificates { .. }),
        "expected NoCaCertificates for garbage file, got: {err}"
    );

    let bad_b64 = tmp.path().join("bad-b64-ca.pem");
    fs::write(
        &bad_b64,
        "-----BEGIN CERTIFICATE-----\n!!!!not-base64!!!!\n-----END CERTIFICATE-----\n",
    )
    .expect("write malformed CA PEM");
    let err = expect_tls_err(
        build_client_tls_connector("localhost", Some(&bad_b64), false),
        "malformed CA PEM",
    );
    assert!(
        matches!(err, TlsError::InvalidCaPem { .. }),
        "expected InvalidCaPem, got: {err}"
    );
    assert_secret_free(&err);

    let bad_der = tmp.path().join("bad-der-ca.pem");
    fs::write(
        &bad_der,
        "-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n",
    )
    .expect("write invalid DER CA");
    let err = expect_tls_err(
        build_client_tls_connector("localhost", Some(&bad_der), false),
        "invalid DER CA",
    );
    assert!(
        matches!(err, TlsError::InvalidCaPem { .. }),
        "expected InvalidCaPem, got: {err}"
    );
    assert_secret_free(&err);

    // 非法 --server-host 在配置阶段即失败（即使 insecure 也不放宽主机名语法）。
    let err = expect_tls_err(
        build_client_tls_connector("bad host!", Some(&missing), true),
        "invalid server host with insecure",
    );
    assert!(
        matches!(err, TlsError::InvalidServerName { .. }),
        "expected InvalidServerName, got: {err}"
    );

    // insecure=true 时不读取 tls_ca：不存在的 CA 路径不会导致失败。
    build_client_tls_connector("localhost", Some(&missing), true)
        .expect("insecure connector must ignore tls_ca");
}

#[tokio::test]
async fn tls13_default_and_tls12_only_client_both_handshake() {
    let tmp = TempDir::new("versions");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    let cert_pem = fs::read_to_string(&material.cert_path).expect("read self-signed PEM");

    // 默认校验连接器（信任自签证书为锚）：优先协商 TLS 1.3。
    let connector = build_client_tls_connector("localhost", Some(&material.cert_path), false)
        .expect("connector trusting self-signed cert");
    let (client13, _server13) = try_handshake(
        &material.acceptor,
        &connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("TLS 1.3 handshake must succeed");
    assert_eq!(
        client13.get_ref().1.protocol_version(),
        Some(ProtocolVersion::TLSv1_3)
    );

    // 仅允许 TLS 1.2 的客户端：服务端显式启用 TLS 1.2 时应完成握手并协商 TLSv1_2。
    let tls12_only = test_client_config(roots_from_pem(&cert_pem), &[&rustls::version::TLS12]);
    let connector12 = TlsConnector::from(Arc::new(tls12_only));
    let (client12, _server12) = try_handshake(
        &material.acceptor,
        &connector12,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("TLS 1.2 handshake must succeed");
    assert_eq!(
        client12.get_ref().1.protocol_version(),
        Some(ProtocolVersion::TLSv1_2)
    );
}

#[tokio::test]
async fn tunnel_acceptor_negotiates_h2_alpn_while_http_acceptors_do_not() {
    let tmp = TempDir::new("alpn");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    let connector = build_client_tls_connector("localhost", Some(&material.cert_path), false)
        .expect("connector trusting self-signed cert");

    // 隧道 acceptor 与隧道客户端都声明 ["h2", "http/1.1"]，协商结果按服务端偏好为 h2；
    // 应用层仍是 HPX3 自定义协议（仅握手 ALPN 外观改变）。
    let (client, server) = try_handshake(
        &material.tunnel_acceptor,
        &connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("tunnel handshake must succeed");
    assert_eq!(client.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
    assert_eq!(server.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));

    // insecure 隧道连接器同样声明 ALPN 并协商 h2。
    let insecure_connector =
        build_client_tls_connector("localhost", None, true).expect("insecure tunnel connector");
    let (client, _server) = try_handshake(
        &material.tunnel_acceptor,
        &insecure_connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("insecure tunnel handshake must succeed");
    assert_eq!(client.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));

    // 管理入口与代理入口共用的 acceptor 不配置 ALPN：即使隧道客户端在 ClientHello 中
    // 提供 h2/http1.1，也不会协商出协议（保持 HTTP/1.1 服务语义，浏览器不会尝试 h2）。
    let (client, server) = try_handshake(
        &material.acceptor,
        &connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("http/1.1 acceptor handshake must succeed");
    assert_eq!(client.get_ref().1.alpn_protocol(), None);
    assert_eq!(server.get_ref().1.alpn_protocol(), None);
}

#[tokio::test]
async fn tunnel_connector_and_acceptor_resume_tls_session_across_reconnects() {
    let tmp = TempDir::new("resumption");
    let data_dir = tmp.path().join("data");
    let material = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    // connector 在整个进程生命周期复用（与 httpx-client 的 run_client_loop 一致），
    // 内部 ClientConfig 的 resumption 缓存跨连接共享。
    let connector = build_client_tls_connector("localhost", Some(&material.cert_path), false)
        .expect("connector trusting self-signed cert");
    let name = || server_name("localhost").expect("DNS name");

    // 首次连接走完整握手；驱动一轮应用数据，让 NewSessionTicket 到达客户端并写入缓存。
    let (mut client, mut server) = try_handshake(&material.tunnel_acceptor, &connector, name())
        .await
        .expect("first handshake");
    assert_eq!(
        client.get_ref().1.handshake_kind(),
        Some(rustls::HandshakeKind::Full),
        "first handshake must be full"
    );
    client.write_all(b"ping").await.expect("client write");
    client.flush().await.expect("client flush");
    let mut buf = [0u8; 4];
    server.read_exact(&mut buf).await.expect("server read");
    server.write_all(b"pong").await.expect("server write");
    server.flush().await.expect("server flush");
    let mut echoed = [0u8; 4];
    client.read_exact(&mut echoed).await.expect("client read");
    assert_eq!(&echoed, b"pong");
    drop(client);
    drop(server);

    // 第二次连接使用同一 connector 与同一 tunnel_acceptor（共享 session_storage）：
    // TLS 会话恢复成功，握手为 Resumed（非完整握手）。
    let (client2, server2) = try_handshake(&material.tunnel_acceptor, &connector, name())
        .await
        .expect("second handshake");
    assert_eq!(
        client2.get_ref().1.handshake_kind(),
        Some(rustls::HandshakeKind::Resumed),
        "reconnect must resume the TLS session"
    );
    assert_eq!(
        server2.get_ref().1.handshake_kind(),
        Some(rustls::HandshakeKind::Resumed),
        "server must also report resumed handshake"
    );
    assert_eq!(
        client2.get_ref().1.alpn_protocol(),
        Some(&b"h2"[..]),
        "resumed tunnel connection keeps negotiated ALPN"
    );
}

// ───────────────────────────── 目标侧 ClientConfig ─────────────────────────────

#[tokio::test]
async fn target_config_default_rejects_self_signed_and_insecure_negotiates_http11() {
    let tmp = TempDir::new("target");
    let pki = generate_test_pki();

    // 默认目标配置：使用系统根，自签目标必须被证书校验拒绝；ALPN 固定 http/1.1。
    let data_dir = tmp.path().join("data");
    let self_signed = load_or_generate_server_tls(None, None, &data_dir).expect("generate");
    let default_config =
        build_target_tls_config("localhost", false).expect("default target config builds");
    assert_eq!(default_config.alpn_protocols, vec![b"http/1.1".to_vec()]);
    let default_connector = TlsConnector::from(Arc::new(default_config));
    let err = try_handshake(
        &self_signed.acceptor,
        &default_connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect_err("default target TLS must reject an untrusted self-signed target");
    assert_unknown_issuer(&err);

    // 显式 insecure=true：可连接测试 PKI 服务端，并协商出 ALPN http/1.1。
    let server_acceptor = TlsAcceptor::from(Arc::new(test_server_config(&pki, &[b"http/1.1"])));
    let insecure_config =
        build_target_tls_config("localhost", true).expect("insecure target config builds");
    assert_eq!(insecure_config.alpn_protocols, vec![b"http/1.1".to_vec()]);
    let insecure_connector = TlsConnector::from(Arc::new(insecure_config));
    let (client, _server) = try_handshake(
        &server_acceptor,
        &insecure_connector,
        server_name("localhost").expect("DNS name"),
    )
    .await
    .expect("insecure target TLS must connect");
    assert_eq!(client.get_ref().1.alpn_protocol(), Some(&b"http/1.1"[..]));
    assert!(
        matches!(
            client.get_ref().1.protocol_version(),
            Some(ProtocolVersion::TLSv1_3) | Some(ProtocolVersion::TLSv1_2)
        ),
        "target TLS must stay within TLS 1.2/1.3"
    );
}

#[test]
fn target_config_rejects_invalid_target_host_even_when_insecure() {
    for insecure in [false, true] {
        let err = expect_tls_err(
            build_target_tls_config("bad host!", insecure),
            "invalid target host",
        );
        assert!(
            matches!(err, TlsError::InvalidServerName { .. }),
            "insecure={insecure}: expected InvalidServerName, got: {err}"
        );
    }
}

// ───────────────────────────── 辅助 ─────────────────────────────

/// 递归列出目录下全部文件的 `相对路径#字节数` 列表，用于断言“只读校验不改动任何文件”。
fn list_files(root: &Path) -> Vec<PathBuf> {
    let mut entries = Vec::new();
    collect_files(root, root, &mut entries);
    entries.sort();
    entries
}

fn collect_files(root: &Path, dir: &Path, entries: &mut Vec<PathBuf>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, entries);
        } else if let Ok(relative) = path.strip_prefix(root) {
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            entries.push(PathBuf::from(format!("{}#{}", relative.display(), size)));
        }
    }
}
