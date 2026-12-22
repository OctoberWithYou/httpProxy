//! `httpx-tls` —— 服务端 TLS 材料加载/自签生成，以及客户端、目标侧 TLS 配置助手。
//!
//! 负责工作包：WP-02（architecture §4.3 / §5.4 / §5.5）。本 crate 是纯库，不做任何网络 I/O；
//! 握手与连接由调用方（`httpx-client`、`httpx-proxy`、`httpx-tunnel`）完成。
//!
//! # 三类能力
//! - [**服务端材料**](server)：[`load_or_generate_server_tls`] 读取配置的 PEM 证书/私钥对，
//!   或（两者皆未配置时）在 `<dataDir>/tls/` 生成/复用自签证书（ECDSA P-256，SAN
//!   `localhost`/`127.0.0.1`/`::1`，有效期 3650 天：`notBefore` = 生成时 UTC − 5 分钟，
//!   `notAfter` = 生成时 UTC + 3650 天）。[`validate_server_tls_pair`] 只校验不落盘，供管理
//!   API 保存配置时使用。返回的 [`ServerTlsMaterial`] 内含共享的 `TlsAcceptor`（ring provider，
//!   仅 TLS 1.3/1.2，不要求客户端证书）。已存在的自签文件损坏/不配对时报
//!   [`TlsError::InvalidSelfSigned`]，提示同时删除两个自签文件后重试重新生成（绝不自动覆盖）。
//! - [**客户端连接器**](client)：[`build_client_tls_connector`] 面向 `httpx-client` 连接隧道端口。
//!   默认使用操作系统根证书校验链与主机名；`tls_ca` 提供时以其 PEM 证书**替换**默认信任根；
//!   `insecure` 仅在显式传入 `true` 时跳过证书链/主机名/有效期校验。握手时请用
//!   [`server_name`] 由 `server_host` 构造 SNI。隧道连接器声明 ALPN `h2`/`http/1.1`
//!   （仅降低 TLS 指纹特征，应用层仍是 HPX3，不做 HTTP/2），并启用内存会话恢复缓存。
//!   服务端 [`ServerTlsMaterial::tunnel_acceptor`] 为隧道提供独立 acceptor（ALPN +
//!   共享内存会话存储），管理/代理入口使用的 [`ServerTlsMaterial::acceptor`] 保持不协商 ALPN。
//! - [**目标侧配置**](client)：[`build_target_tls_config`] 返回供 `httpx-tunnel::forward`
//!   使用的 `rustls::ClientConfig`（系统根或显式 `insecure`，ALPN `http/1.1`）。
//!
//! # 加密提供者与协议版本
//! 全项目只使用 rustls 的 **ring** provider（禁用 aws-lc-rs）：本 crate 的每个 `ServerConfig` /
//! `ClientConfig` 都通过 `builder_with_provider(ring::default_provider())` 显式指定 provider，
//! 并显式限定为 TLS 1.3 / TLS 1.2。因此即使进程尚未安装全局默认 provider，这些构建函数也能
//! 正常工作；二进制入口仍可在启动时调用一次 [`init_crypto`] 以满足其它直接使用 rustls 的代码。
//!
//! # 不变量
//! - 自签材料只在证书与私钥两个文件**都不存在**且配置证书为 `None` 时生成；已存在的文件
//!   绝不覆盖（含只存在其一的残缺情况、生成期间被并发创建的情况）。
//! - 配置的 PEM 只读；校验失败不会改写用户文件，也不会回退到自签材料。
//! - 错误消息只含路径/原因，不包含证书或私钥的 PEM 内容；[`ServerTlsMaterial`] 只暴露路径。
//!   `insecure` 只跳过证书链、主机名与有效期校验，TLS 握手签名仍由 ring 验证。
//!
//! # 示例
//! ```no_run
//! use std::path::Path;
//!
//! // 服务端：未配置证书时生成/复用到 <dataDir>/tls/self-signed.{crt,key}
//! let material = httpx_tls::load_or_generate_server_tls(None, None, Path::new("data"))?;
//! let _acceptor = material.acceptor.clone();
//! let _tunnel_acceptor = material.tunnel_acceptor.clone();
//!
//! // 客户端：默认校验系统根 + 主机名；显式传入 tls_ca 可替换信任锚
//! let connector = httpx_tls::build_client_tls_connector("localhost", None, false)?;
//! let name = httpx_tls::server_name("localhost")?;
//! # let _ = (connector, name);
//! # Ok::<(), httpx_tls::TlsError>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod client;
pub mod error;
pub mod server;

pub use client::{build_client_tls_connector, build_target_tls_config, server_name};
pub use error::TlsError;
pub use server::{load_or_generate_server_tls, validate_server_tls_pair, ServerTlsMaterial};

use std::sync::Arc;

use rustls::crypto::CryptoProvider;

/// 隧道客户端/服务端握手声明的 ALPN 协议列表（仅降低 TLS 指纹特征；应用层仍是 HPX3，不做 HTTP/2）。
///
/// 管理入口与代理入口（HTTP/1.1 服务）的 acceptor 不设置 ALPN，不协商 `h2`。
pub const TUNNEL_ALPN_PROTOCOLS: [&[u8]; 2] = [b"h2", b"http/1.1"];

/// TLS 会话恢复内存缓存容量上限（客户端与隧道服务端各自有界）。
pub(crate) const SESSION_CACHE_CAPACITY: usize = 256;

/// 本 crate 所有 `ServerConfig` / `ClientConfig` 使用的协议版本集合：TLS 1.3 优先、兼容 TLS 1.2。
///
/// 不包含 TLS 1.1 及更早版本（SSLv3/TLS1.0/TLS1.1 永不被启用）。
pub(crate) const PROTOCOL_VERSIONS: &[&rustls::SupportedProtocolVersion] =
    &[&rustls::version::TLS13, &rustls::version::TLS12];

/// 安装进程级默认加密提供者为 ring，供直接使用 rustls 默认 provider 的代码（以及本 crate
/// 的调用方）使用。
///
/// 幂等且不会覆盖先前已安装的提供者：`install_default` 每个进程最多成功一次，之后调用返回
/// `Err(provider)`，这里有意忽略该返回值并保留首个安装者。本 crate 自己构建的所有
/// `ServerConfig` / `ClientConfig` 都显式传入 ring provider，**不依赖**本函数是否被调用。
///
/// 建议两个二进制在 `main` 最早阶段调用一次；本 crate 只安装 ring provider，全项目禁用
/// aws-lc-rs 等其它 provider。
pub fn init_crypto() {
    match ring_provider_owned().install_default() {
        Ok(()) => {}
        // 进程已安装过全局 provider：保留既有安装（可能是本函数此前调用成功的 ring）。
        // 本 crate 的配置显式绑定 ring，不读取全局默认值，因此无需报错。
        Err(_already_installed) => {}
    }
}

/// 构造本 crate 统一使用的 ring 加密提供者（每次返回独立实例）。
pub(crate) fn ring_provider() -> Arc<CryptoProvider> {
    Arc::new(ring_provider_owned())
}

/// rustls 0.23.49 中构造 ring provider 的唯一公开入口。
///
/// 为什么局部允许弃用：rustls 0.23.48 起把 `ring::default_provider` 标记为 deprecated，理由
/// 是 ring 不支持后量子算法；但本项目 architecture §3.2 / K-01 明确统一使用 ring（构建机
/// 无 cmake/nasm，禁用 aws-lc-rs），且该版本没有提供其它可构造 ring provider 的公开 API。
/// 该 allow 仅作用于这一行构造；协议版本仍由 [`PROTOCOL_VERSIONS`] 显式限定为 TLS 1.3/1.2。
#[allow(
    deprecated,
    reason = "architecture mandates ring; rustls 0.23.49 exposes no other public ring provider constructor"
)]
fn ring_provider_owned() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}
