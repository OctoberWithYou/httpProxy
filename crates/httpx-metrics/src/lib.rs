//! `httpx-metrics` —— 指标注册表、快照、周期汇总、SQLite 存储/历史与趋势（WP-04）。
//!
//! 模块与职责（`docs/architecture.md` §10.1–§10.3、§4.3）：
//! - [`registry`]：[`Metrics`] 句柄与全部埋点方法、原子计数/分桶/速率窗口/周期 IP·路径表、
//!   [`Metrics::build_snapshots`] 汇总，以及 [`RequestMeta`]/[`TargetOutcome`]/[`FrameKind`]/
//!   [`InstanceState`] 等埋点共享类型与 [`normalize_path`]/[`normalize_method`]；
//! - [`snapshot`]：与 `GET /api/metrics/snapshot` 字段一致的 [`Snapshot`]、[`InstanceSnapshot`]、
//!   [`SnapshotSet`] 与 history 响应 DTO；
//! - [`store`]：[`MetricsStore`] —— 有界队列 + 独立写线程 + WAL SQLite 四表三视图、保留期清理、
//!   `trend_totals` 与 `history` 只读查询；
//! - [`service`]：[`MetricsService`] —— 初始零快照、1s 速率采样、周期汇总、热配置通知、关闭排空与
//!   进程健康采样。
//!
//! 典型接线（`httpx-server`）：`MetricsService::start(config_provider, <dataDir>/metrics/metrics.db, cancel)`
//! → 把 `service.metrics()` 交给 `httpx-proxy`/`httpx-tunnel` 埋点 → 管理 API 用 `service.api_value()`、
//! `service.store().history(..)`/`trend_totals(..)`；配置变更后调用 `service.notify_config_changed()`。
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod registry;
pub mod service;
pub mod snapshot;
pub mod store;

pub use registry::*;
pub use service::*;
pub use snapshot::*;
pub use store::*;
