//! `httpx-proxy` —— 实例代理入口：HTTPS listener、白名单、额度/限额、头策略、SSE 桥接、在线隧道
//! 客户端池与并发控制（WP-06；architecture §5.4/§9.2/§9.3；api-contract §5）。
//!
//! # 模块
//! - [`runtime`]：[`ProxyRuntime`]（`ArcSwap<HotProxyConfig>` 热配置、round-robin 客户端池、
//!   [`ClientLease`] 在线租约、在途计数/并发上限/`accepting`、`wait_idle`、`close_all_clients`、
//!   `request_stop`、`finish_stop`）。
//! - [`listener`]：[`spawn_instance_servers`] 启动 proxy+tunnel 两个监听循环（TLS 10s 握手超时且
//!   响应连接取消、hyper 1 HTTP/1.1 驱动带 10s `header_read_timeout` + 显式头大小/数量/缓冲上限、
//!   `accept_tunnel` + 客户端注册、取消与强制收尾）。入口连接并发有硬上限
//!   （[`MAX_PROXY_CONNECTIONS`]/[`MAX_TUNNEL_CONNECTIONS`]）：名额满时淘汰最旧的尚未完成首请求头/
//!   TLS 认证的待定连接（已建立连接不被淘汰），无待定可淘汰则丢弃新 TCP；慢头/半开连接不能无限
//!   占用任务或内存，也不能饿死正常的新请求。`runtime.active_proxy_connections()` /
//!   `active_tunnel_connections()` 可观测当前存活连接任务数。
//! - [`service`]：[`handle_request`] 严格按 architecture §9.2 顺序的请求管线（accepting → 白名单
//!   → 接纳/并发 → 方法 → 读体限额 → 过滤请求头 → round-robin 派发 `TunnelSession::request_with_ctx`
//!   → Buffered/SSE 响应过滤与回写 → Metrics/访问日志）；SSE 响应体由 `SseBridge` 包装
//!   `TunnelChunkStream`，逐块计 `sse_event_ctx`、正常结束 `sse_completed_ctx`、错误/下游 Drop
//!   `sse_aborted_ctx` + `chunks.abort()`（`ABORT(DOWNSTREAM_CLOSED)`）。
//! - [`headers`]：请求/响应头过滤固定集合 + `Connection` 逐项 + 伪头、SSE Content-Type 判定、
//!   目标 Host authority 规则、无 query 的访问日志路径。
//!
//! # 与 `httpx-server`（WP-10/11）的接线
//! 1. 实例管理器绑定并设非阻塞两个 `std::net::TcpListener` → [`InstanceListeners`]；
//! 2. `let handles = spawn_instance_servers(instance_id, config, listeners, acceptor, tunnel_acceptor, metrics, cancel)?;`
//! 3. 运行中热 PATCH：`handles.runtime.update_hot(&new_config, true)`（一次性重写代理/隧道快照）；
//!    令牌轮换：`handles.runtime.close_all_clients()`；
//! 4. 停止：`handles.runtime.clone().request_stop()`（可选，立刻拒绝新请求/停止 accept）→
//!    `handles.runtime.clone().finish_stop(Duration::from_secs(3)).await` → 此时两端口已释放，
//!    可 `let _ = handles.join.await;`。
//!
//! # 指标归属（WP-04 t41/t42 约定）
//! - 每个已接纳请求在入口 `request_admitted` 获得唯一 `RequestCtx`；之后全部经 `*_ctx` 方法：
//!   `request_body_read_ctx`（成功读完体一次；413 不计）、tunnel 内 `target_dispatched`/
//!   `target_outcome_ctx`（同一 ctx 克隆）、代理终态 `request_completed_ctx`/`request_failed_ctx`/
//!   `sse_completed_ctx`/`sse_aborted_ctx` 每令牌恰好一次；
//! - `sse_started` 为无令牌事件，仅 `ctx.is_tracked()` 时调用；`sse_event_ctx` 每写出一个
//!   `SSE_CHUNK` 数据块一次（`sse.events` 与 tunnel `target.sseEvents` 按同一帧计数一致）；
//! - 白名单拦截只调用 `request_blocked`（不计 `http.requests`）；停止期间 `SERVICE_UNAVAILABLE`
//!   不接纳、不计正常统计；
//! - target 失败/中止由 tunnel 的 `target_outcome_ctx` 计 `target.failures`/`errors.target` 一次，
//!   代理终态 `request_failed_ctx(category="target")` 只消费 credit；SSE 目标中断由
//!   `sse_aborted_ctx` 清理 credit 并计 aborted/failed（不重复加 errors）。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod headers;
pub mod listener;
pub mod runtime;
pub mod service;

pub use headers::{
    filter_request_headers, filter_response_headers, is_allowed_method, is_sse_content_type,
    path_without_query, target_host_authority, ALLOWED_METHODS, ALLOW_HEADER_VALUE,
};
pub use listener::{
    spawn_instance_servers, InstanceListeners, InstanceServerHandles, HTTP_HEADER_READ_TIMEOUT,
    MAX_HTTP_BUFFER_SIZE, MAX_HTTP_HEADERS, MAX_HTTP_HEADER_SIZE, MAX_PROXY_CONNECTIONS,
    MAX_TUNNEL_CONNECTIONS, TLS_HANDSHAKE_TIMEOUT,
};
pub use runtime::{ClientLease, ProxyRuntime, ProxyRuntimeInitError};
pub use service::{handle_request, ProxyBody};
