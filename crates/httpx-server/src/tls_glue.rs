//! TLS 装配胶水（WP-08，architecture §2.1/§2.3/§6.1）：调用 `httpx-tls` 加载配置 PEM 或复用/生成
//! 自签材料，并提供管理入口的 HTTPS 服务循环（hyper HTTP/1 + tokio-rustls acceptor + axum Router）。
//! 明文 HTTP 连接在 TLS 握手阶段失败并直接关闭（不写任何 HTTP 响应）；同一 `ServerTlsMaterial`
//! 的 `TlsAcceptor` 可被未来实例监听共享。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use httpx_tls::{load_or_generate_server_tls, ServerTlsMaterial, TlsError};
use httpx_types::ServerConfig;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// 生产默认 TLS 握手超时（10s；与隧道/管理读超时对齐，超时/取消即关闭连接并释放任务与连接名额）。
pub const DEFAULT_TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// 生产默认 HTTP/1 请求头读取超时（10s；未在期限内完成完整头部的连接被 hyper 关闭）。
pub const DEFAULT_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// 显式 HTTP/1 读缓冲上限（64 KiB；收紧 hyper 默认的更大缓冲，防超大头部占用内存）。
pub const DEFAULT_HTTP1_MAX_BUF_SIZE: usize = 64 * 1024;
/// 显式 HTTP/1 最大头数量（100；与 hyper 默认一致，超额返回错误并关闭连接）。
pub const DEFAULT_HTTP1_MAX_HEADERS: usize = 100;
/// 管理入口最大并发连接数（超出时 accept 后立即关闭新 TCP，不创建任务）。
pub const DEFAULT_MAX_ADMIN_CONNECTIONS: usize = 256;
/// 管理入口在途连接收到取消后的宽限（5s；与 listener 内部 drain 宽限一致）。
pub const ADMIN_CONNECTION_DRAIN_GRACE: Duration = Duration::from_secs(5);

/// 管理入口 TLS/HTTP 连接防护配置（生产用 [`AdminServerConfig::default`]：TLS 握手 10s、HTTP 头 10s、
/// 缓冲 64 KiB、头数上限 100、并发连接 256；测试可缩短超时验证半包/慢头关闭）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdminServerConfig {
    /// TLS 握手超时（与 cancel 竞争；超时 debug 记录并关闭）。
    pub tls_handshake_timeout: Duration,
    /// hyper HTTP/1 `header_read_timeout`（完整读取请求头的最长时间）。
    pub header_read_timeout: Duration,
    /// hyper HTTP/1 `max_buf_size`（读缓冲/头部累计上限）。
    pub max_buf_size: usize,
    /// hyper HTTP/1 `max_headers`（请求头数量上限）。
    pub max_headers: usize,
    /// 并发连接上限（tokio Semaphore；超出时立即关闭新连接）。
    pub max_connections: usize,
}

impl Default for AdminServerConfig {
    fn default() -> Self {
        Self {
            tls_handshake_timeout: DEFAULT_TLS_HANDSHAKE_TIMEOUT,
            header_read_timeout: DEFAULT_HEADER_READ_TIMEOUT,
            max_buf_size: DEFAULT_HTTP1_MAX_BUF_SIZE,
            max_headers: DEFAULT_HTTP1_MAX_HEADERS,
            max_connections: DEFAULT_MAX_ADMIN_CONNECTIONS,
        }
    }
}

/// TLS 加载失败（启动致命错误；不含 PEM 内容/私钥）。
#[derive(Debug, thiserror::Error)]
pub enum TlsGlueError {
    /// `httpx-tls` 校验/生成/加载失败。
    #[error("TLS 材料准备失败: {0}")]
    Tls(#[from] TlsError),
}

/// 启动时加载的服务端 TLS 材料与来源信息（`None` 表示 `<dataDir>/tls/self-signed.*`）。
pub struct LoadedTls {
    /// 共享 acceptor 的材料。
    pub material: ServerTlsMaterial,
    /// 实际采用的配置证书路径（None=自签）。
    pub cert_file: Option<String>,
    /// 实际采用的配置私钥路径（None=自签）。
    pub key_file: Option<String>,
}

/// 初始化 ring provider 并加载/生成服务端 TLS 材料（配置 PEM 或自签；失败不回退、不覆盖）。
pub fn load_server_tls(values: &ServerConfig, data_dir: &Path) -> Result<LoadedTls, TlsGlueError> {
    httpx_tls::init_crypto();
    let material = load_or_generate_server_tls(
        values.tls_cert_file.as_deref(),
        values.tls_key_file.as_deref(),
        data_dir,
    )?;
    Ok(LoadedTls {
        material,
        cert_file: values.tls_cert_file.clone(),
        key_file: values.tls_key_file.clone(),
    })
}

/// 管理入口单个 listener 的 accept/连接服务循环（生产默认防护配置
/// [`AdminServerConfig::default`]，见 [`serve_admin_listener_with_config`]）。
pub async fn serve_admin_listener(
    listener: TcpListener,
    material: ServerTlsMaterial,
    router: Router,
    cancel: CancellationToken,
) {
    serve_admin_listener_with_config(
        listener,
        material,
        router,
        cancel,
        AdminServerConfig::default(),
    )
    .await;
}

/// 同 [`serve_admin_listener`]，可注入 [`AdminServerConfig`]（测试用短超时验证慢/半包连接）。
///
/// `cancel` 触发后停止 accept；每个在途连接同时收到 cancel，调用 hyper `graceful_shutdown` 并等待
/// 当前请求完成（最多 [`ADMIN_CONNECTION_DRAIN_GRACE`] 5s）；整体 drain 等待由调用方以 ≤6s 外层预算
/// 约束并等待所有连接任务结束。TLS 握手与 accept 受握手超时、cancel 竞争；HTTP/1 读取受
/// `header_read_timeout`、`max_buf_size`、`max_headers` 约束；并发连接由 Semaphore 限制。
pub async fn serve_admin_listener_with_config(
    listener: TcpListener,
    material: ServerTlsMaterial,
    router: Router,
    cancel: CancellationToken,
    config: AdminServerConfig,
) {
    let acceptor = material.acceptor.clone();
    let connection_limit = Arc::new(Semaphore::new(config.max_connections.max(1)));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((tcp_stream, peer)) => {
                        let Ok(permit) = connection_limit.clone().try_acquire_owned() else {
                            tracing::warn!(%peer, max_connections = config.max_connections, "管理入口连接数达到上限，立即关闭新连接");
                            drop(tcp_stream);
                            continue;
                        };
                        let acceptor = acceptor.clone();
                        let router = router.clone();
                        let connection_cancel = cancel.clone();
                        connections.spawn(async move {
                            let _permit = permit;
                            serve_connection(tcp_stream, peer, acceptor, router, connection_cancel, config).await;
                        });
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "管理入口 accept 失败");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }

    // 停止新连接后等待在途连接完成其当前请求（连接任务内同时收到 cancel 并 graceful_shutdown，
    // 单连接最多 ADMIN_CONNECTION_DRAIN_GRACE 宽限；这里等待所有连接任务释放资源）。
    let drain = async { while connections.join_next().await.is_some() {} };
    if tokio::time::timeout(Duration::from_secs(5), drain)
        .await
        .is_err()
    {
        tracing::warn!("管理入口优雅关闭超时，强制结束剩余连接");
        connections.abort_all();
    }
}

async fn serve_connection(
    tcp_stream: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    acceptor: tokio_rustls::TlsAcceptor,
    router: Router,
    cancel: CancellationToken,
    config: AdminServerConfig,
) {
    let _ = tcp_stream.set_nodelay(true);
    // TLS 握手同时受超时与 cancel 约束：半包/不发送 ClientHello 的连接不会无限占用任务与缓冲。
    let handshake = tokio::time::timeout(config.tls_handshake_timeout, acceptor.accept(tcp_stream));
    let handshake_result = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            tracing::debug!(%peer, "管理入口在 TLS 握手阶段收到取消，关闭连接");
            return;
        }
        result = handshake => result,
    };
    let tls_stream = match handshake_result {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            // 明文 HTTP 发到 HTTPS 端口会在此握手失败：直接关闭，不回写任何 HTTP 字节。
            tracing::debug!(%peer, error = %error, "管理入口 TLS 握手失败，已关闭连接");
            return;
        }
        Err(_elapsed) => {
            tracing::debug!(
                %peer,
                timeout_ms = config.tls_handshake_timeout.as_millis() as u64,
                "管理入口 TLS 握手超时，已关闭连接"
            );
            return;
        }
    };
    let io = TokioIo::new(tls_stream);
    // 每个连接注入 TCP 对端 IP：登录计数与会话绑定只信此扩展，不读取 X-Forwarded-For。
    let router = router.layer(axum::Extension(crate::state::PeerIp(peer.ip())));
    let service = TowerToHyperService::new(router);
    let mut builder = http1::Builder::new();
    // hyper 1.x 的 header_read_timeout 依赖显式 Timer；不设置会在运行时 panic。
    builder.timer(TokioTimer::new());
    builder.header_read_timeout(config.header_read_timeout);
    builder.max_buf_size(config.max_buf_size);
    builder.max_headers(config.max_headers);
    let connection = builder.serve_connection(io, service);
    tokio::pin!(connection);
    tokio::select! {
        result = connection.as_mut() => {
            if let Err(error) = result {
                tracing::debug!(%peer, error = %error, "管理入口连接结束（错误）");
            }
        }
        _ = cancel.cancelled() => {
            connection.as_mut().graceful_shutdown();
            match tokio::time::timeout(ADMIN_CONNECTION_DRAIN_GRACE, connection.as_mut()).await {
                Ok(_) => {}
                Err(_) => {
                    tracing::debug!(%peer, "管理入口连接在关闭宽限内未完成，强制关闭");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use axum::Json;
    use std::fs;
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-tls-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp tls dir");
        dir
    }

    fn health_router() -> Router {
        Router::new().route(
            "/api/health",
            get(|| async { Json(serde_json::json!({"status": "ok", "version": "test"})) }),
        )
    }

    async fn start_server(
        config: AdminServerConfig,
    ) -> (
        SocketAddr,
        CancellationToken,
        tokio::task::JoinHandle<()>,
        PathBuf,
    ) {
        let dir = temp_dir("server");
        let material = httpx_tls::load_or_generate_server_tls(None, None, &dir)
            .expect("self-signed TLS material");
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind admin listener");
        let addr = listener.local_addr().expect("local addr");
        let cancel = CancellationToken::new();
        let task = tokio::spawn(serve_admin_listener_with_config(
            listener,
            material,
            health_router(),
            cancel.clone(),
            config,
        ));
        (addr, cancel, task, dir)
    }

    async fn tls_connect(addr: SocketAddr) -> tokio_rustls::client::TlsStream<TcpStream> {
        let connector = httpx_tls::build_client_tls_connector("127.0.0.1", None, true)
            .expect("build client connector");
        let name = httpx_tls::server_name("127.0.0.1").expect("server name");
        let tcp = TcpStream::connect(addr).await.expect("tcp connect");
        connector.connect(name, tcp).await.expect("tls handshake")
    }

    async fn tls_health(addr: SocketAddr) -> String {
        tokio::time::timeout(Duration::from_secs(3), async {
            let mut stream = tls_connect(addr).await;
            stream
                .write_all(
                    b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
                )
                .await
                .expect("write health request");
            let mut response = Vec::new();
            stream
                .read_to_end(&mut response)
                .await
                .expect("read health response");
            String::from_utf8_lossy(&response).into_owned()
        })
        .await
        .expect("TLS health request timed out")
    }

    #[test]
    fn default_admin_config_declares_explicit_timeouts_and_limits() {
        let config = AdminServerConfig::default();
        assert_eq!(config.tls_handshake_timeout, Duration::from_secs(10));
        assert_eq!(config.header_read_timeout, Duration::from_secs(10));
        assert_eq!(config.max_buf_size, 64 * 1024);
        assert_eq!(config.max_headers, 100);
        assert_eq!(config.max_connections, 256);
        assert_eq!(ADMIN_CONNECTION_DRAIN_GRACE, Duration::from_secs(5));
    }

    #[tokio::test]
    async fn partial_client_hello_times_out_releases_connection_slot_and_health_still_works() {
        let config = AdminServerConfig {
            tls_handshake_timeout: Duration::from_millis(180),
            header_read_timeout: Duration::from_millis(300),
            max_connections: 1,
            ..AdminServerConfig::default()
        };
        let (addr, cancel, task, dir) = start_server(config).await;
        let mut raw = TcpStream::connect(addr).await.expect("raw tcp connect");
        // 只发送 ClientHello 记录头与少量片段后挂起，不完成握手。
        raw.write_all(&[0x16, 0x03, 0x01, 0x00, 0x20, 0x01, 0x02, 0x03, 0x04])
            .await
            .expect("write partial ClientHello");
        let started = Instant::now();
        let mut buffer = [0u8; 32];
        let read = tokio::time::timeout(Duration::from_secs(2), raw.read(&mut buffer))
            .await
            .expect("server must close partial ClientHello within handshake timeout");
        let closed_after = started.elapsed();
        match read {
            Ok(0) => {}
            Err(_reset) => {}
            Ok(n) => {
                panic!("partial handshake must be closed without application data, got {n} bytes")
            }
        }
        assert!(
            closed_after >= Duration::from_millis(100),
            "connection closed before configured handshake timeout could be exercised: {closed_after:?}"
        );
        assert!(
            closed_after < Duration::from_millis(1500),
            "handshake timeout not enforced: {closed_after:?}"
        );
        drop(raw);

        // max_connections=1：超时连接必须已释放名额与任务，正常 TLS /api/health 仍 200。
        let response = tls_health(addr).await;
        assert!(response.starts_with("HTTP/1.1 200"), "response={response}");
        assert!(
            response.contains("\"status\":\"ok\""),
            "response={response}"
        );

        cancel.cancel();
        tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .expect("server task must exit")
            .expect("server task join");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn slow_incomplete_http_headers_time_out_while_health_remains_200() {
        let config = AdminServerConfig {
            tls_handshake_timeout: Duration::from_secs(2),
            header_read_timeout: Duration::from_millis(220),
            max_connections: 8,
            ..AdminServerConfig::default()
        };
        let (addr, cancel, task, dir) = start_server(config).await;
        let mut slow = tls_connect(addr).await;
        slow.write_all(b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Incomplete: ")
            .await
            .expect("write incomplete HTTP headers");
        let started = Instant::now();

        // 慢头连接挂起期间，另一条正常 TLS 连接仍可访问 /api/health 并得到 200。
        let response = tls_health(addr).await;
        assert!(response.starts_with("HTTP/1.1 200"), "response={response}");
        assert!(
            response.contains("\"status\":\"ok\""),
            "response={response}"
        );

        let mut buffer = [0u8; 64];
        let read = tokio::time::timeout(Duration::from_secs(1), slow.read(&mut buffer))
            .await
            .expect("incomplete HTTP headers must be closed by header_read_timeout");
        match read {
            Ok(0) => {}
            Err(_reset) => {}
            Ok(n) => panic!("expected timeout close, got {n} bytes: {:?}", &buffer[..n]),
        }
        let closed_after = started.elapsed();
        assert!(
            closed_after < Duration::from_secs(1),
            "slow header connection was not closed promptly: {closed_after:?}"
        );
        drop(slow);

        cancel.cancel();
        tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .expect("server task must exit")
            .expect("server task join");
        let _ = fs::remove_dir_all(&dir);
    }
}
