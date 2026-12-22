//! 实例管理域服务（WP-10，architecture §8）：`InstanceManager` 全生命周期、instances.json 原子持久化、
//! 双栈监听绑定、httpx-proxy 运行时启停/热更新/令牌轮换、自动恢复与审计。
//!
//! 状态机：`Stopped ⇄ Starting → Running → Stopping → Stopped`。`desiredState` 仅由 start/stop 驱动；
//! 普通 start 绑定失败置 `stopped`，自动恢复失败保持 `running` 以便下次重启重试。所有写操作先原子写
//! `instances.json` 成功再提交内存/热更新/返回；审计在持久化和提交后、响应前写入，审计失败返回 500
//! （不回滚已落盘业务变更）。运行中实例的结构字段 PATCH 409 `INSTANCE_RUNNING` 整单拒绝；热字段经
//! `ProxyRuntime::update_hot`，请求级 AUTH_OK 快照字段（`targetTlsInsecure`、`targetConnectTimeoutMs`、
//! `targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`）实际变化及令牌变化/轮换时调用
//! `close_all_clients`，既有客户端按既有退避重连并取得新 `SERVER_AUTH_OK`；`compressionLevel`/
//! `heartbeatIntervalSeconds` 为连接级（K-07），不触发断连。令牌永不进入日志/审计。

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use httpx_metrics::MetricsService;
use httpx_proxy::{spawn_instance_servers, InstanceListeners, ProxyRuntime};
use httpx_tls::ServerTlsMaterial;
use httpx_types::{
    apply_instance_create, apply_instance_patch, validate_instance_config,
    validate_instance_create, validate_instance_create_conflicts, validate_instance_patch,
    validate_instance_patch_conflicts, ApiError, DesiredState, FieldError, InstanceConfig,
    InstanceCreate, InstancePatch, InstanceState, InstanceStatus, InstanceView,
};
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::audit::{AuditAction, AuditDraft, AuditResult, AuditStore};
use crate::config_store::{new_topology_lock, TopologyLock};
use crate::util::atomic_file::{atomic_write, read_to_string};

/// `instances.json` 文件名与版本。
pub const INSTANCES_JSON_FILE: &str = "instances.json";
/// 当前文件版本。
pub const INSTANCES_VERSION: u32 = 1;

/// 操作来源（审计 actor/sourceIp；REST 传入会话管理员与 TCP peer IP，自动恢复使用 system）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestActor {
    /// 操作者。
    pub actor: String,
    /// 来源 IP 或 `system`。
    pub source_ip: String,
}

impl RequestActor {
    /// 构造指定 actor/sourceIp。
    pub fn new(actor: impl Into<String>, source_ip: impl Into<String>) -> Self {
        Self {
            actor: actor.into(),
            source_ip: source_ip.into(),
        }
    }
    /// 自动恢复等系统操作。
    pub fn system() -> Self {
        Self::new("system", "system")
    }
    /// 管理 API 操作（actor=admin）。
    pub fn admin(source_ip: impl Into<String>) -> Self {
        Self::new("admin", source_ip)
    }
}

/// 实例端口查询提供器：返回 `(effective.adminPort, values.adminPort)`（两者都参与冲突检查）。
pub type AdminPortProvider = Arc<dyn Fn() -> (u16, u16) + Send + Sync>;

/// 便捷：固定 effective/values admin 端口。
pub fn fixed_admin_ports(effective: u16, values: u16) -> AdminPortProvider {
    Arc::new(move || (effective, values))
}

/// 启动加载 `instances.json` 的错误（启动致命；不静默丢弃）。
#[derive(Debug, thiserror::Error)]
pub enum InstanceLoadError {
    /// 读写文件失败。
    #[error("instances.json I/O 失败: {0}")]
    Io(String),
    /// JSON/字段/冲突校验失败。
    #[error("instances.json 非法: {0}")]
    Invalid(String),
}

struct RunningRuntime {
    runtime: Arc<ProxyRuntime>,
    join: JoinHandle<()>,
    cancel: CancellationToken,
}

struct EntryInner {
    order: u64,
    config: InstanceConfig,
    desired: DesiredState,
    state: InstanceState,
    since: DateTime<Utc>,
    last_error: Option<String>,
    runtime: Option<RunningRuntime>,
}

struct InstanceEntry {
    op_lock: Mutex<()>,
    inner: RwLock<EntryInner>,
}

#[derive(Default)]
struct EntryTable {
    entries: BTreeMap<uuid::Uuid, Arc<InstanceEntry>>,
    order: Vec<uuid::Uuid>,
}

struct ManagerInner {
    table: RwLock<EntryTable>,
    persist_lock: Mutex<()>,
    topology_lock: TopologyLock,
    path: PathBuf,
    tls: ServerTlsMaterial,
    metrics: Arc<MetricsService>,
    audit: AuditStore,
    admin_ports: AdminPortProvider,
    shutting_down: AtomicBool,
}

/// 实例管理器（廉价克隆共享同一状态/持久化锁）。
#[derive(Clone)]
pub struct InstanceManager {
    inner: Arc<ManagerInner>,
}

#[derive(Serialize)]
struct InstancesFileOut {
    version: u32,
    instances: Vec<PersistedEntryOut>,
}

#[derive(Serialize)]
struct PersistedEntryOut {
    #[serde(flatten)]
    config: InstanceConfig,
    #[serde(rename = "desiredState")]
    desired_state: DesiredState,
}

fn serialize_entries(entries: &[(InstanceConfig, DesiredState)]) -> Vec<u8> {
    let out = InstancesFileOut {
        version: INSTANCES_VERSION,
        instances: entries
            .iter()
            .map(|(config, desired)| PersistedEntryOut {
                config: config.clone(),
                desired_state: *desired,
            })
            .collect(),
    };
    let mut bytes = serde_json::to_vec_pretty(&out)
        .unwrap_or_else(|_| b"{\"version\":1,\"instances\":[]}".to_vec());
    if bytes.last() != Some(&b'\n') {
        bytes.push(b'\n');
    }
    bytes
}

fn empty_file_bytes() -> Vec<u8> {
    serialize_entries(&[])
}

fn view_from_inner(inner: &EntryInner) -> InstanceView {
    let connected_clients = inner
        .runtime
        .as_ref()
        .map_or(0, |runtime| runtime.runtime.connected_clients());
    InstanceView::new(
        inner.config.clone(),
        inner.desired,
        InstanceStatus {
            state: inner.state,
            since: inner.since,
            last_error: inner.last_error.clone(),
            connected_clients,
        },
    )
}

fn io_err(context: &str, error: impl std::fmt::Display) -> ApiError {
    tracing::error!(error = %error, "{context}");
    ApiError::internal(context)
}

fn safe_log_value(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|character| {
            if character.is_control() || character.is_whitespace() {
                '_'
            } else {
                character
            }
        })
        .take(max_chars)
        .collect()
}

/// 安全可读失败原因（仅静态文本，不拼接可能含秘密/请求体的底层错误消息）。
fn instance_failure_reason(error_code: &str) -> &'static str {
    match error_code {
        "PORT_IN_USE" => "port_in_use (listener bind failed or port occupied)",
        "PORT_CONFLICT" => "port_conflict (port already assigned)",
        "NAME_CONFLICT" => "name_conflict (instance name already exists)",
        "INSTANCE_RUNNING" => "instance_running (operation requires stopped instance)",
        "NOT_FOUND" => "not_found (instance does not exist)",
        "VALIDATION_FAILED" => "validation_failed (request validation error)",
        "BAD_REQUEST" => "bad_request (malformed or structurally invalid request body)",
        "PAYLOAD_TOO_LARGE" => "payload_too_large (request body exceeds limit)",
        "INTERNAL_ERROR" => "internal_error (persistence or audit failure)",
        _ => "request_failed",
    }
}

/// `instance.start` 失败审计 detail（R-120/api-contract §4.10）：`errorCode` + 安全可读 `reason` +
/// 字段/实例名；只使用静态错误码/字段名/实例名与静态安全原因文本，不含堆栈、源码路径、令牌、
/// 私钥、口令或请求体。
fn port_in_use_audit_detail(name: &str, field: &str) -> Value {
    json!({
        "name": name,
        "errorCode": "PORT_IN_USE",
        "field": field,
        "reason": instance_failure_reason("PORT_IN_USE"),
    })
}

/// 实例业务失败日志（module=instance、warn；字段仅 action/result/errorCode/field/安全 reason/实例名，
/// 不包含令牌、私钥、请求体、口令或底层可能含敏感数据的错误文本）。
pub(crate) fn log_instance_failure(
    id: Option<uuid::Uuid>,
    action: &str,
    error: &ApiError,
    name: Option<&str>,
    stage: &str,
) {
    let code = safe_log_value(error.code, 48);
    let field = error
        .details
        .first()
        .map(|detail| safe_log_value(&detail.field, 64))
        .filter(|field| !field.is_empty())
        .unwrap_or_else(|| safe_log_value(stage, 64));
    let reason = instance_failure_reason(error.code);
    let name = name.map(|value| safe_log_value(value, 64));
    if let Some(id) = id {
        tracing::warn!(
            target: "instance",
            instance_id = %id,
            "instance event action={} result=failure errorCode={} field={} name={} reason={}",
            action,
            code,
            field,
            name.as_deref().unwrap_or("-"),
            reason
        );
    } else {
        tracing::warn!(
            target: "instance",
            "instance event action={} result=failure errorCode={} field={} name={} reason={}",
            action,
            code,
            field,
            name.as_deref().unwrap_or("-"),
            reason
        );
    }
}

/// 生成 32 字节随机数的 base64url-no-pad 令牌（43 字符）。
pub fn generate_tunnel_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

struct BindFailure {
    field: &'static str,
    port: u16,
    detail: String,
}

/// 仅“无 IPv6 栈”错误允许回退 IPv4-only；AddrInUse/权限/其它错误必须向上传播并原子释放。
fn is_ipv6_unavailable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::AddrNotAvailable | io::ErrorKind::Unsupported
    )
}

fn bind_dual_stack_port(port: u16) -> io::Result<StdTcpListener> {
    let bind_v4 = || -> io::Result<StdTcpListener> {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        // 允许在旧连接 TIME_WAIT/FIN_WAIT 期间重新绑定（不影响与活跃监听/占位端口的
        // AddrInUse 冲突检测），避免崩溃重启后实例端口长时间绑定失败。
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&SocketAddr::from(([0u8; 4], port)).into())?;
        socket.listen(1024)?;
        let listener: StdTcpListener = socket.into();
        listener.set_nonblocking(true)?;
        Ok(listener)
    };
    let bind_v6_dual = || -> io::Result<StdTcpListener> {
        let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        socket.set_only_v6(false)?;
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&SocketAddr::from(([0u16; 8], port)).into())?;
        socket.listen(1024)?;
        let listener: StdTcpListener = socket.into();
        listener.set_nonblocking(true)?;
        Ok(listener)
    };
    // 方案 B（PM/SE 2026-12-21 书面豁免，SE 同步 architecture §8.3 / WBS WP-10）：主路径直接绑定并
    // 保留单个 [::]:port、v6only=false 双栈 listener（无 probe/drop，无 TOCTOU）。仅 IPv6 栈不可用
    // （AddrNotAvailable/Unsupported）时 warn 并回退 IPv4-only；AddrInUse 等其它错误一律返回错误，
    // 由调用方释放已绑定 listener 并返回 409 PORT_IN_USE。
    match bind_v6_dual() {
        Ok(listener) => Ok(listener),
        Err(v6_error) if is_ipv6_unavailable(&v6_error) => {
            tracing::warn!(port, error = %v6_error, "IPv6 双栈监听不可用（AddrNotAvailable/Unsupported），回退 IPv4-only");
            bind_v4()
        }
        Err(v6_error) => Err(v6_error),
    }
}

fn bind_instance_listeners(config: &InstanceConfig) -> Result<InstanceListeners, BindFailure> {
    let proxy = bind_dual_stack_port(config.proxy_port).map_err(|error| BindFailure {
        field: "proxyPort",
        port: config.proxy_port,
        detail: error.to_string(),
    })?;
    let tunnel = bind_dual_stack_port(config.tunnel_port).map_err(|error| BindFailure {
        field: "tunnelPort",
        port: config.tunnel_port,
        detail: error.to_string(),
    })?;
    Ok(InstanceListeners { proxy, tunnel })
}

const INSTANCE_FILE_FIELDS: [&str; 18] = [
    "id",
    "name",
    "proxyPort",
    "tunnelPort",
    "targetScheme",
    "targetHost",
    "targetPort",
    "ipWhitelist",
    "tunnelIpWhitelist",
    "compressionLevel",
    "tunnelToken",
    "maxRequestBodyBytes",
    "maxConcurrentRequests",
    "heartbeatIntervalSeconds",
    "targetConnectTimeoutMs",
    "targetResponseHeaderTimeoutMs",
    "targetTlsInsecure",
    "desiredState",
];

const INSTANCE_CONFIG_FIELDS: [&str; 16] = [
    "name",
    "proxyPort",
    "tunnelPort",
    "targetScheme",
    "targetHost",
    "targetPort",
    "ipWhitelist",
    "tunnelIpWhitelist",
    "compressionLevel",
    "tunnelToken",
    "maxRequestBodyBytes",
    "maxConcurrentRequests",
    "heartbeatIntervalSeconds",
    "targetConnectTimeoutMs",
    "targetResponseHeaderTimeoutMs",
    "targetTlsInsecure",
];

/// 运行中 PATCH 后需刷新既有隧道客户端的请求级 AUTH_OK 快照字段：客户端在 `SERVER_AUTH_OK` 时为
/// 连接缓存 `TargetForwarder`（`targetTlsInsecure`/两个 target 超时）与 codec 请求体上限
/// （`maxRequestBodyBytes`）。HPX3 v3 wire/AUTH_OK 格式不变：这些字段实际变化时服务端在
/// `update_hot` 后关闭既有客户端，客户端按既有重连逻辑取得含新值的 `SERVER_AUTH_OK`。
/// `compressionLevel`/`heartbeatIntervalSeconds` 是连接级语义（K-07），`ipWhitelist`/
/// `tunnelIpWhitelist`/`maxConcurrentRequests`/`name` 由服务端每请求/每次新接入即时读取，
/// 均不在此集合、不得触发断连。
const CLIENT_AUTH_SNAPSHOT_FIELDS: [&str; 4] = [
    "targetTlsInsecure",
    "targetConnectTimeoutMs",
    "targetResponseHeaderTimeoutMs",
    "maxRequestBodyBytes",
];

/// `changed_fields`（实际值发生变化的字段名）是否命中需要既有客户端重连刷新的请求级 AUTH_OK
/// 快照字段。仅运行中 PATCH 的真实变化会走到调用点（no-op 已在计算后提前返回）。
fn client_reconnect_required(changed_fields: &[String]) -> bool {
    changed_fields
        .iter()
        .any(|field| CLIENT_AUTH_SNAPSHOT_FIELDS.contains(&field.as_str()))
}

impl InstanceManager {
    /// 启动加载 `<dataDir>/instances.json`：缺失→写空文件；逐项严格校验（非法项/重复 id/名称/端口/
    /// 与 admin 端口冲突→Err，不静默丢弃）；未知字段忽略并 warn（返回 warnings）；version 缺失按 1，
    /// 非 1 非法。所有条目初始 `Stopped`，保留 `desiredState` 供 `auto_resume` 使用。
    pub fn load_or_initialize(
        data_dir: impl Into<PathBuf>,
        tls: ServerTlsMaterial,
        metrics: Arc<MetricsService>,
        audit: AuditStore,
        admin_ports: AdminPortProvider,
    ) -> Result<(Self, Vec<String>), InstanceLoadError> {
        Self::load_or_initialize_with_topology(
            data_dir,
            tls,
            metrics,
            audit,
            admin_ports,
            new_topology_lock(),
        )
    }

    /// 同 [`InstanceManager::load_or_initialize`]，但与 ConfigStore 共享同一拓扑写锁（WP-11 传入
    /// `config.topology_lock()` 或 `config.set_topology_lock(manager.topology_lock())`）。
    pub fn load_or_initialize_with_topology(
        data_dir: impl Into<PathBuf>,
        tls: ServerTlsMaterial,
        metrics: Arc<MetricsService>,
        audit: AuditStore,
        admin_ports: AdminPortProvider,
        topology_lock: TopologyLock,
    ) -> Result<(Self, Vec<String>), InstanceLoadError> {
        let data_dir = data_dir.into();
        fs::create_dir_all(&data_dir)
            .map_err(|error| InstanceLoadError::Io(format!("创建 dataDir 失败: {error}")))?;
        let path = data_dir.join(INSTANCES_JSON_FILE);
        let mut warnings = Vec::new();
        let mut table = EntryTable::default();
        let existing =
            read_to_string(&path).map_err(|error| InstanceLoadError::Io(error.to_string()))?;
        let now = Utc::now();
        let entries: Vec<(InstanceConfig, DesiredState)> = match existing {
            None => {
                atomic_write(&path, &empty_file_bytes()).map_err(|error| {
                    InstanceLoadError::Io(format!("初始化 instances.json 失败: {error}"))
                })?;
                Vec::new()
            }
            Some(text) => {
                let raw: Value = serde_json::from_str(&text).map_err(|error| {
                    InstanceLoadError::Invalid(format!("JSON 语法错误: {error}"))
                })?;
                let Some(object) = raw.as_object() else {
                    return Err(InstanceLoadError::Invalid(
                        "顶层必须是 JSON object".to_owned(),
                    ));
                };
                if let Some(version) = object.get("version") {
                    if version.as_u64() != Some(u64::from(INSTANCES_VERSION)) {
                        return Err(InstanceLoadError::Invalid("version 必须为 1".to_owned()));
                    }
                }
                for key in object.keys() {
                    if key != "version" && key != "instances" {
                        warnings.push(format!("instances.json 未知顶层字段 {key:?} 已忽略"));
                    }
                }
                let Some(array) = object.get("instances").and_then(Value::as_array) else {
                    return Err(InstanceLoadError::Invalid(
                        "instances 必须为数组".to_owned(),
                    ));
                };
                let mut parsed = Vec::with_capacity(array.len());
                for (index, item) in array.iter().enumerate() {
                    let Some(entry_object) = item.as_object() else {
                        return Err(InstanceLoadError::Invalid(format!(
                            "instances[{index}] 必须为对象"
                        )));
                    };
                    for key in entry_object.keys() {
                        if !INSTANCE_FILE_FIELDS.contains(&key.as_str()) {
                            warnings.push(format!("instances[{index}] 未知字段 {key:?} 已忽略"));
                        }
                    }
                    let desired = match entry_object.get("desiredState") {
                        None => DesiredState::Stopped,
                        Some(value) => match value.as_str() {
                            Some("stopped") => DesiredState::Stopped,
                            Some("running") => DesiredState::Running,
                            _ => {
                                return Err(InstanceLoadError::Invalid(format!(
                                    "instances[{index}].desiredState 非法"
                                )))
                            }
                        },
                    };
                    let config: InstanceConfig =
                        serde_json::from_value(item.clone()).map_err(|error| {
                            InstanceLoadError::Invalid(format!(
                                "instances[{index}] 字段解析失败: {error}"
                            ))
                        })?;
                    validate_instance_config(&config).map_err(|error| {
                        let detail = error
                            .details
                            .iter()
                            .map(|field| format!("{}: {}", field.field, field.message))
                            .collect::<Vec<_>>()
                            .join("; ");
                        InstanceLoadError::Invalid(format!(
                            "instances[{index}] 配置非法: {} {detail}",
                            error.message
                        ))
                    })?;
                    parsed.push((config, desired));
                }
                // 资源级冲突校验：重复 id、名称（trim+ASCII 小写）、端口互斥及 admin 端口。
                let (effective_admin, values_admin) = (admin_ports)();
                let mut ids = HashSet::new();
                let mut names = HashSet::new();
                let mut ports = vec![effective_admin];
                if values_admin != effective_admin {
                    ports.push(values_admin);
                }
                for (index, (config, _)) in parsed.iter().enumerate() {
                    if !ids.insert(config.id) {
                        return Err(InstanceLoadError::Invalid(format!(
                            "instances[{index}] 重复 id"
                        )));
                    }
                    let name_key = config.name.trim().to_ascii_lowercase();
                    if !names.insert(name_key) {
                        return Err(InstanceLoadError::Invalid(format!(
                            "instances[{index}] 重复名称"
                        )));
                    }
                    for port in [config.proxy_port, config.tunnel_port] {
                        if ports.contains(&port) {
                            return Err(InstanceLoadError::Invalid(format!(
                                "instances[{index}] 端口 {port} 与其它实例或管理端口冲突"
                            )));
                        }
                        ports.push(port);
                    }
                }
                parsed
            }
        };
        for (index, (config, desired)) in entries.into_iter().enumerate() {
            if table.entries.contains_key(&config.id) {
                return Err(InstanceLoadError::Invalid("重复实例 id".to_owned()));
            }
            let id = config.id;
            table.order.push(id);
            table.entries.insert(
                id,
                Arc::new(InstanceEntry {
                    op_lock: Mutex::new(()),
                    inner: RwLock::new(EntryInner {
                        order: index as u64 + 1,
                        config,
                        desired,
                        state: InstanceState::Stopped,
                        since: now,
                        last_error: None,
                        runtime: None,
                    }),
                }),
            );
        }
        let manager = Self {
            inner: Arc::new(ManagerInner {
                table: RwLock::new(table),
                persist_lock: Mutex::new(()),
                topology_lock,
                path,
                tls,
                metrics,
                audit,
                admin_ports,
                shutting_down: AtomicBool::new(false),
            }),
        };
        Ok((manager, warnings))
    }

    /// 共享拓扑写锁句柄（WP-11 可传给 `ConfigStore::set_topology_lock`）。
    pub fn topology_lock(&self) -> TopologyLock {
        self.inner.topology_lock.clone()
    }

    /// 关闭门控：置位后 `auto_resume` 不再启动后续实例（在途的单个 start 会完成，由关闭方 await 后统一停止）。
    pub fn begin_shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
    }

    /// 是否已进入关闭门控。
    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutting_down.load(Ordering::SeqCst)
    }

    fn table_read(&self) -> std::sync::RwLockReadGuard<'_, EntryTable> {
        self.inner
            .table
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }
    fn table_write(&self) -> std::sync::RwLockWriteGuard<'_, EntryTable> {
        self.inner
            .table
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }
    fn admin_port_list(&self) -> Vec<u16> {
        let (effective, values) = (self.inner.admin_ports)();
        if effective == values {
            vec![effective]
        } else {
            vec![effective, values]
        }
    }
    fn existing_configs(&self, exclude: Option<uuid::Uuid>) -> Vec<InstanceConfig> {
        let table = self.table_read();
        table
            .order
            .iter()
            .filter(|id| Some(**id) != exclude)
            .filter_map(|id| table.entries.get(id))
            .map(|entry| {
                entry
                    .inner
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .config
                    .clone()
            })
            .collect()
    }
    fn build_snapshot_bytes(
        &self,
        table: &EntryTable,
        exclude: Option<uuid::Uuid>,
        override_one: Option<(uuid::Uuid, InstanceConfig, DesiredState)>,
        extra: Option<(InstanceConfig, DesiredState)>,
    ) -> Vec<u8> {
        let mut entries = Vec::new();
        for id in &table.order {
            if Some(*id) == exclude {
                continue;
            }
            let Some(entry) = table.entries.get(id) else {
                continue;
            };
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            if let Some((override_id, config, desired)) = &override_one {
                if override_id == id {
                    entries.push((config.clone(), *desired));
                    continue;
                }
            }
            entries.push((inner.config.clone(), inner.desired));
        }
        if let Some(extra) = extra {
            entries.push(extra);
        }
        serialize_entries(&entries)
    }
    fn write_snapshot_guarded(&self, bytes: &[u8]) -> Result<(), ApiError> {
        atomic_write(&self.inner.path, bytes).map_err(|error| io_err("实例持久化失败", error))
    }
    /// 内部 helper：调用方必须已持有 `persist_lock`（事务锁覆盖校验→写盘→内存提交）。
    fn persist_one_locked(
        &self,
        id: uuid::Uuid,
        config: &InstanceConfig,
        desired: DesiredState,
    ) -> Result<(), ApiError> {
        let bytes = {
            let table = self.table_read();
            self.build_snapshot_bytes(&table, None, Some((id, config.clone(), desired)), None)
        };
        self.write_snapshot_guarded(&bytes)
    }
    async fn audit(
        &self,
        actor: &RequestActor,
        action: AuditAction,
        id: uuid::Uuid,
        result: AuditResult,
        detail: Value,
    ) -> Result<(), ApiError> {
        let action_name = action.as_str();
        let result_name = result.as_str();
        let success = matches!(result, AuditResult::Success);
        let failure_summary = if success {
            None
        } else {
            let code = detail
                .get("errorCode")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN");
            let field = detail.get("field").and_then(Value::as_str).unwrap_or("-");
            let name = detail.get("name").and_then(Value::as_str).unwrap_or("-");
            Some((
                safe_log_value(code, 48),
                safe_log_value(field, 64),
                safe_log_value(name, 64),
                instance_failure_reason(code),
            ))
        };
        let draft = AuditDraft::new(
            actor.actor.clone(),
            actor.source_ip.clone(),
            action,
            format!("instance:{id}"),
            result,
            detail,
        );
        match self.inner.audit.append(draft).await {
            Ok(_) => {
                if let Some((code, field, name, reason)) = failure_summary {
                    tracing::warn!(
                        target: "instance",
                        instance_id = %id,
                        "instance event action={} result={} errorCode={} field={} name={} reason={}",
                        action_name,
                        result_name,
                        code,
                        field,
                        name,
                        reason
                    );
                } else {
                    tracing::info!(
                        target: "instance",
                        instance_id = %id,
                        "instance event action={} result={}",
                        action_name,
                        result_name
                    );
                }
                Ok(())
            }
            Err(error) => {
                tracing::warn!(
                    target: "instance",
                    instance_id = %id,
                    "instance event action={} result=failure errorCode=INTERNAL_ERROR field=audit name=- reason=audit_write_failed",
                    action_name
                );
                Err(io_err("实例审计写入失败", error))
            }
        }
    }
    fn view_for(&self, id: uuid::Uuid) -> Result<InstanceView, ApiError> {
        let table = self.table_read();
        let entry = table
            .entries
            .get(&id)
            .ok_or_else(|| ApiError::not_found("实例不存在"))?;
        let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
        Ok(view_from_inner(&inner))
    }

    /// 列出全部实例（创建顺序）。
    pub fn list(&self) -> Vec<InstanceView> {
        let table = self.table_read();
        table
            .order
            .iter()
            .filter_map(|id| table.entries.get(id))
            .map(|entry| {
                let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
                view_from_inner(&inner)
            })
            .collect()
    }

    /// 获取单实例视图（不存在 404 NOT_FOUND）。
    pub fn get(&self, id: uuid::Uuid) -> Result<InstanceView, ApiError> {
        self.view_for(id)
    }

    /// 创建实例：严格校验 + 名称/端口冲突（含 effective/values adminPort）→ 生成 UUID/43 字符令牌 →
    /// 先原子持久化含新条目的文件 → 插入内存（Stopped/desired Stopped）→ 审计 → 返回视图。
    pub async fn create(
        &self,
        req: InstanceCreate,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let requested_name = req.name.clone();
        let result = self.create_inner(req, actor).await;
        if let Err(error) = &result {
            log_instance_failure(
                None,
                "instance.create",
                error,
                Some(&requested_name),
                "create",
            );
        }
        result
    }

    async fn create_inner(
        &self,
        req: InstanceCreate,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        validate_instance_create(&req)?;
        let id = uuid::Uuid::new_v4();
        let generated = generate_tunnel_token();
        let config = apply_instance_create(&req, id, &generated)?;
        let desired = DesiredState::Stopped;
        let _topology = self.inner.topology_lock.lock().await;
        let _persist = self.inner.persist_lock.lock().await;
        let now = Utc::now();
        {
            let table = self.table_read();
            let existing: Vec<InstanceConfig> = table
                .order
                .iter()
                .filter_map(|id| table.entries.get(id))
                .map(|entry| {
                    entry
                        .inner
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .config
                        .clone()
                })
                .collect();
            validate_instance_create_conflicts(&req, &existing, &self.admin_port_list())?;
            let next_order = table
                .entries
                .values()
                .map(|entry| {
                    entry
                        .inner
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .order
                })
                .max()
                .unwrap_or(0)
                + 1;
            let bytes =
                self.build_snapshot_bytes(&table, None, None, Some((config.clone(), desired)));
            self.write_snapshot_guarded(&bytes)?;
            drop(table);
            let mut table = self.table_write();
            table.order.push(id);
            table.entries.insert(
                id,
                Arc::new(InstanceEntry {
                    op_lock: Mutex::new(()),
                    inner: RwLock::new(EntryInner {
                        order: next_order,
                        config: config.clone(),
                        desired,
                        state: InstanceState::Stopped,
                        since: now,
                        last_error: None,
                        runtime: None,
                    }),
                }),
            );
        }
        self.audit(
            actor,
            AuditAction::InstanceCreate,
            id,
            AuditResult::Success,
            json!({"name": config.name, "proxyPort": config.proxy_port, "tunnelPort": config.tunnel_port}),
        )
        .await?;
        self.view_for(id)
    }

    /// PATCH 实例（原子）：字段/冲突/运行中限制校验 → 无变化直接 200 → 先持久化成功 → 提交配置 →
    /// 运行中 hot 字段经 `update_hot`；令牌变化或请求级 AUTH_OK 快照字段（`targetTlsInsecure`、
    /// `targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`）实际变化时
    /// `close_all_clients()` 让既有客户端重连取新 AUTH_OK（实例不重启、since/desiredState/token 不变）
    /// → 审计（令牌仅记 changed）。仅 `compressionLevel`/`heartbeatIntervalSeconds`/`ipWhitelist`/
    /// `tunnelIpWhitelist`/`maxConcurrentRequests`/`name` 变化不触发断连。
    pub async fn patch(
        &self,
        id: uuid::Uuid,
        patch: &InstancePatch,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let result = self.patch_inner(id, patch, actor).await;
        if let Err(error) = &result {
            log_instance_failure(Some(id), "instance.update", error, None, "update");
        }
        result
    }

    async fn patch_inner(
        &self,
        id: uuid::Uuid,
        patch: &InstancePatch,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let entry = {
            let table = self.table_read();
            table
                .entries
                .get(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("实例不存在"))?
        };
        let _op = entry.op_lock.lock().await;
        let _topology = self.inner.topology_lock.lock().await;
        let _persist = self.inner.persist_lock.lock().await;
        let (current, is_running, desired) = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            (
                inner.config.clone(),
                inner.state == InstanceState::Running,
                inner.desired,
            )
        };
        validate_instance_patch(&current, patch)?;
        let existing = self.existing_configs(Some(id));
        validate_instance_patch_conflicts(
            &current,
            patch,
            is_running,
            &existing,
            &self.admin_port_list(),
        )?;
        let new_config = apply_instance_patch(&current, patch)?;
        let old_value = serde_json::to_value(&current).unwrap_or(Value::Null);
        let new_value = serde_json::to_value(&new_config).unwrap_or(Value::Null);
        let mut changed_fields = Vec::new();
        if let (Some(old_map), Some(new_map)) = (old_value.as_object(), new_value.as_object()) {
            for field in INSTANCE_CONFIG_FIELDS {
                if let (Some(old), Some(new)) = (old_map.get(field), new_map.get(field)) {
                    if old != new {
                        changed_fields.push(field.to_string());
                    }
                }
            }
        }
        if changed_fields.is_empty() {
            return self.view_for(id);
        }
        self.persist_one_locked(id, &new_config, desired)?;
        let runtime = {
            let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
            inner.config = new_config.clone();
            inner
                .runtime
                .as_ref()
                .map(|runtime| runtime.runtime.clone())
        };
        let token_changed = changed_fields.iter().any(|field| field == "tunnelToken");
        let auth_snapshot_changed = client_reconnect_required(&changed_fields);
        if is_running {
            if let Some(runtime) = &runtime {
                runtime.update_hot(&new_config, true);
                // token 变化仍立即断开（旧令牌失效）；4 个请求级 AUTH_OK 快照字段实际变化时同样关闭
                // 既有隧道，由客户端既有重连逻辑取新 AUTH_OK（wire v3 不变）。
                if token_changed || auth_snapshot_changed {
                    runtime.close_all_clients();
                }
            }
        }
        drop(_persist);
        drop(_topology);
        drop(_op);
        let changed_fields_log = changed_fields.join(",");
        let mut detail = json!({"changedFields": changed_fields});
        if token_changed {
            detail["tunnelToken"] = json!("changed");
        }
        self.audit(
            actor,
            AuditAction::InstanceUpdate,
            id,
            AuditResult::Success,
            detail,
        )
        .await?;
        if token_changed {
            // PATCH 修改 tunnelToken：除 instance.update 外另记 token.rotate（detail 仅 rotated:true）。
            self.audit(
                actor,
                AuditAction::InstanceTokenRotate,
                id,
                AuditResult::Success,
                json!({"rotated": true}),
            )
            .await?;
        }
        tracing::info!(
            target: "instance",
            instance_id = %id,
            "instance updated changed_fields={}",
            changed_fields_log
        );
        self.view_for(id)
    }

    /// 删除实例：仅 `Stopped` 可删（否则 409 INSTANCE_RUNNING）；先原子写不含该条目的文件成功再移除。
    pub async fn delete(&self, id: uuid::Uuid, actor: &RequestActor) -> Result<(), ApiError> {
        let result = self.delete_inner(id, actor).await;
        if let Err(error) = &result {
            log_instance_failure(Some(id), "instance.delete", error, None, "delete");
        }
        result
    }

    async fn delete_inner(&self, id: uuid::Uuid, actor: &RequestActor) -> Result<(), ApiError> {
        let entry = {
            let table = self.table_read();
            table
                .entries
                .get(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("实例不存在"))?
        };
        let _op = entry.op_lock.lock().await;
        let name = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            if inner.state != InstanceState::Stopped || inner.runtime.is_some() {
                return Err(ApiError::instance_running(vec![FieldError::new(
                    "id",
                    "实例运行中，不能删除",
                )]));
            }
            inner.config.name.clone()
        };
        let _topology = self.inner.topology_lock.lock().await;
        let _persist = self.inner.persist_lock.lock().await;
        let bytes = {
            let table = self.table_read();
            self.build_snapshot_bytes(&table, Some(id), None, None)
        };
        self.write_snapshot_guarded(&bytes)?;
        {
            let mut table = self.table_write();
            table.entries.remove(&id);
            table.order.retain(|existing| *existing != id);
        }
        self.audit(
            actor,
            AuditAction::InstanceDelete,
            id,
            AuditResult::Success,
            json!({"name": name}),
        )
        .await?;
        Ok(())
    }

    /// 启动实例（幂等）：已运行直接返回；否则绑定双栈端口（IPv4 必须成功/IPv6 不可用降级 warn；
    /// 失败原子释放返回 409 PORT_IN_USE 并记录 lastError）→ `spawn_instance_servers`（不等待客户端）→
    /// 置 Running/desired Running → 持久化 → 审计；持久化失败停止已启动 runtime 并返回 500。
    pub async fn start(
        &self,
        id: uuid::Uuid,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let entry = {
            let table = self.table_read();
            table.entries.get(&id).cloned()
        };
        let Some(entry) = entry else {
            let error = ApiError::not_found("实例不存在");
            log_instance_failure(Some(id), "instance.start", &error, None, "start");
            return Err(error);
        };
        self.start_entry(id, entry, actor, false).await
    }

    async fn start_entry(
        &self,
        id: uuid::Uuid,
        entry: Arc<InstanceEntry>,
        actor: &RequestActor,
        resume: bool,
    ) -> Result<InstanceView, ApiError> {
        let _op = entry.op_lock.lock().await;
        if resume && self.is_shutting_down() {
            return Err(ApiError::internal("服务正在关闭，自动恢复已取消"));
        }
        let (config, previous_desired, already_running) = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            (
                inner.config.clone(),
                inner.desired,
                inner.state == InstanceState::Running && inner.runtime.is_some(),
            )
        };
        if already_running {
            return self.view_for(id);
        }
        {
            let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
            inner.state = InstanceState::Starting;
            inner.last_error = None;
        }
        let failure_desired = if resume {
            previous_desired
        } else {
            DesiredState::Stopped
        };
        let listeners = match bind_instance_listeners(&config) {
            Ok(listeners) => listeners,
            Err(failure) => {
                let message = format!(
                    "PORT_IN_USE: {} 端口 {} 绑定失败: {}",
                    failure.field, failure.port, failure.detail
                );
                {
                    let _topology = self.inner.topology_lock.lock().await;
                    let _persist = self.inner.persist_lock.lock().await;
                    {
                        let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                        inner.state = InstanceState::Stopped;
                        inner.desired = failure_desired;
                        inner.since = Utc::now();
                        inner.last_error = Some(message);
                        inner.runtime = None;
                    }
                    if let Err(error) = self.persist_one_locked(id, &config, failure_desired) {
                        tracing::warn!(error = %error, "启动失败状态持久化失败");
                    }
                }
                self.audit(
                    actor,
                    AuditAction::InstanceStart,
                    id,
                    AuditResult::Failure,
                    port_in_use_audit_detail(&config.name, failure.field),
                )
                .await?;
                let field = failure.field;
                return Err(ApiError::port_in_use(
                    "实例端口绑定失败",
                    vec![FieldError::new(
                        field,
                        format!("端口 {} 已被占用或无法绑定", failure.port),
                    )],
                ));
            }
        };
        let cancel = CancellationToken::new();
        let handles = match spawn_instance_servers(
            id,
            config.clone(),
            listeners,
            self.inner.tls.acceptor.clone(),
            self.inner.tls.tunnel_acceptor.clone(),
            Arc::new(self.inner.metrics.metrics()),
            cancel.clone(),
        ) {
            Ok(handles) => handles,
            Err(error) => {
                let message = format!("PORT_IN_USE: 启动监听失败: {error}");
                {
                    let _topology = self.inner.topology_lock.lock().await;
                    let _persist = self.inner.persist_lock.lock().await;
                    {
                        let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                        inner.state = InstanceState::Stopped;
                        inner.desired = failure_desired;
                        inner.since = Utc::now();
                        inner.last_error = Some(message);
                        inner.runtime = None;
                    }
                    let _ = self.persist_one_locked(id, &config, failure_desired);
                }
                self.audit(
                    actor,
                    AuditAction::InstanceStart,
                    id,
                    AuditResult::Failure,
                    port_in_use_audit_detail(&config.name, "proxyPort"),
                )
                .await?;
                return Err(ApiError::port_in_use(
                    "实例端口绑定失败",
                    vec![FieldError::new(
                        "proxyPort",
                        format!("实例监听无法启动: {error}"),
                    )],
                ));
            }
        };
        let runtime_handle = handles.runtime.clone();
        {
            let _topology = self.inner.topology_lock.lock().await;
            let _persist = self.inner.persist_lock.lock().await;
            {
                let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                inner.state = InstanceState::Running;
                inner.desired = DesiredState::Running;
                inner.last_error = None;
                inner.since = Utc::now();
                inner.runtime = Some(RunningRuntime {
                    runtime: handles.runtime,
                    join: handles.join,
                    cancel: cancel.clone(),
                });
            }
            if let Err(error) = self.persist_one_locked(id, &config, DesiredState::Running) {
                let runtime = {
                    let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                    inner.state = InstanceState::Stopped;
                    inner.desired = DesiredState::Stopped;
                    inner.since = Utc::now();
                    inner.runtime.take()
                };
                drop(_persist);
                drop(_topology);
                drop(_op);
                if let Some(runtime) = runtime {
                    runtime.runtime.clone().request_stop();
                    runtime
                        .runtime
                        .clone()
                        .finish_stop(Duration::from_secs(3))
                        .await;
                    runtime.cancel.cancel();
                    let _ = runtime.join.await;
                }
                let _ = runtime_handle;
                log_instance_failure(
                    Some(id),
                    "instance.start",
                    &error,
                    Some(&config.name),
                    "persist",
                );
                return Err(error);
            }
        }
        self.audit(
            actor,
            AuditAction::InstanceStart,
            id,
            AuditResult::Success,
            json!({"name": config.name}),
        )
        .await?;
        self.view_for(id)
    }

    /// 停止实例（幂等）：已停止直接返回（since 不变）；否则 request_stop → finish_stop(3s) → 取消令牌
    /// 并 await accept 任务确保端口释放 → 置 Stopped/desired Stopped → 持久化 → 审计。
    pub async fn stop(
        &self,
        id: uuid::Uuid,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let entry = {
            let table = self.table_read();
            table.entries.get(&id).cloned()
        };
        let Some(entry) = entry else {
            let error = ApiError::not_found("实例不存在");
            log_instance_failure(Some(id), "instance.stop", &error, None, "stop");
            return Err(error);
        };
        let _op = entry.op_lock.lock().await;
        let (already_stopped, name) = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            (
                inner.state == InstanceState::Stopped && inner.runtime.is_none(),
                inner.config.name.clone(),
            )
        };
        if already_stopped {
            return self.view_for(id);
        }
        let runtime = {
            let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
            inner.state = InstanceState::Stopping;
            inner.runtime.take()
        };
        if let Some(runtime) = runtime {
            runtime.runtime.clone().request_stop();
            runtime
                .runtime
                .clone()
                .finish_stop(Duration::from_secs(3))
                .await;
            runtime.cancel.cancel();
            if tokio::time::timeout(Duration::from_secs(3), runtime.join)
                .await
                .is_err()
            {
                tracing::warn!(%id, "实例 stop 等待 accept 任务退出超时");
            }
        }
        {
            let _topology = self.inner.topology_lock.lock().await;
            let _persist = self.inner.persist_lock.lock().await;
            let config = {
                let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                inner.state = InstanceState::Stopped;
                inner.desired = DesiredState::Stopped;
                inner.last_error = None;
                inner.since = Utc::now();
                inner.runtime = None;
                inner.config.clone()
            };
            if let Err(error) = self.persist_one_locked(id, &config, DesiredState::Stopped) {
                log_instance_failure(Some(id), "instance.stop", &error, Some(&name), "persist");
                return Err(error);
            }
        }
        self.audit(
            actor,
            AuditAction::InstanceStop,
            id,
            AuditResult::Success,
            json!({"name": name}),
        )
        .await?;
        self.view_for(id)
    }

    /// 轮换隧道令牌（running/stopped 均可）：生成新 43 字符令牌 → 持久化 → 更新配置 → running 时
    /// `update_hot` + `close_all_clients`（旧隧道立即断开）→ 审计（detail 仅 rotated:true，不含令牌）。
    pub async fn rotate_token(
        &self,
        id: uuid::Uuid,
        actor: &RequestActor,
    ) -> Result<InstanceView, ApiError> {
        let entry = {
            let table = self.table_read();
            table
                .entries
                .get(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("实例不存在"))?
        };
        let _op = entry.op_lock.lock().await;
        let _topology = self.inner.topology_lock.lock().await;
        let _persist = self.inner.persist_lock.lock().await;
        let (mut new_config, is_running, desired) = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            (
                inner.config.clone(),
                inner.state == InstanceState::Running,
                inner.desired,
            )
        };
        new_config.tunnel_token = generate_tunnel_token();
        self.persist_one_locked(id, &new_config, desired)?;
        let runtime = {
            let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
            inner.config = new_config.clone();
            inner
                .runtime
                .as_ref()
                .map(|runtime| runtime.runtime.clone())
        };
        if is_running {
            if let Some(runtime) = runtime {
                runtime.update_hot(&new_config, true);
                runtime.close_all_clients();
            }
        }
        drop(_persist);
        drop(_topology);
        drop(_op);
        self.audit(
            actor,
            AuditAction::InstanceTokenRotate,
            id,
            AuditResult::Success,
            json!({"rotated": true}),
        )
        .await?;
        self.view_for(id)
    }

    /// 重启自动恢复：按创建顺序仅处理 `desiredState=running` 的实例，逐项 `start`；失败仅保留该实例
    /// `Stopped + lastError`、`desired` 保持 Running（下次重启重试），不 panic、不影响其它实例。
    /// 返回每个被处理实例的结果供调用方记录；不等待客户端连接。
    pub async fn auto_resume(&self) -> Vec<(uuid::Uuid, Result<InstanceView, ApiError>)> {
        if self.is_shutting_down() {
            return Vec::new();
        }
        let targets: Vec<(uuid::Uuid, Arc<InstanceEntry>)> = {
            let table = self.table_read();
            table
                .order
                .iter()
                .filter_map(|id| table.entries.get(id).map(|entry| (*id, entry.clone())))
                .filter(|(_, entry)| {
                    let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
                    inner.desired == DesiredState::Running
                        && !(inner.state == InstanceState::Running && inner.runtime.is_some())
                })
                .collect()
        };
        let mut results = Vec::new();
        for (id, entry) in targets {
            if self.is_shutting_down() {
                break;
            }
            let result = self
                .start_entry(id, entry, &RequestActor::system(), true)
                .await;
            results.push((id, result));
        }
        results
    }

    /// 单个实例关闭（shutdown 专用）：与 `stop` 相同的 R-41 语义，但即使已 `Stopped` 而
    /// `desiredState=Running`（例如 auto_resume 失败后被门控跳过）也会落盘 `desired=Stopped` 并审计
    /// `instance.stop`；整体受共享 deadline 约束（宽限 ≤3s，到点 finish_stop(0)/abort accept join）。
    async fn shutdown_entry(
        &self,
        id: uuid::Uuid,
        actor: &RequestActor,
        deadline: Instant,
    ) -> Result<InstanceView, ApiError> {
        let entry = {
            let table = self.table_read();
            table
                .entries
                .get(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("实例不存在"))?
        };
        let _op = entry.op_lock.lock().await;
        let (already_stopped, name, desired) = {
            let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
            (
                inner.state == InstanceState::Stopped && inner.runtime.is_none(),
                inner.config.name.clone(),
                inner.desired,
            )
        };
        if already_stopped && desired == DesiredState::Stopped {
            return self.view_for(id);
        }
        if !already_stopped {
            let runtime = {
                let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                inner.state = InstanceState::Stopping;
                inner.runtime.take()
            };
            if let Some(runtime) = runtime {
                runtime.runtime.clone().request_stop();
                let remaining = deadline.saturating_duration_since(Instant::now());
                let grace = remaining.min(Duration::from_secs(3));
                runtime.runtime.clone().finish_stop(grace).await;
                runtime.cancel.cancel();
                let join_budget = deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_secs(3));
                if join_budget.is_zero() {
                    runtime.join.abort();
                    let _ = runtime.join.await;
                } else if tokio::time::timeout(join_budget, runtime.join)
                    .await
                    .is_err()
                {
                    tracing::warn!(%id, "实例关闭等待 accept 任务退出超时");
                }
            }
        }
        {
            let _topology = self.inner.topology_lock.lock().await;
            let _persist = self.inner.persist_lock.lock().await;
            let config = {
                let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                inner.state = InstanceState::Stopped;
                inner.desired = DesiredState::Stopped;
                inner.last_error = None;
                if !already_stopped {
                    inner.since = Utc::now();
                }
                inner.runtime = None;
                inner.config.clone()
            };
            if let Err(error) = self.persist_one_locked(id, &config, DesiredState::Stopped) {
                log_instance_failure(Some(id), "instance.stop", &error, Some(&name), "persist");
                return Err(error);
            }
        }
        self.audit(
            actor,
            AuditAction::InstanceStop,
            id,
            AuditResult::Success,
            json!({"name": name}),
        )
        .await?;
        self.view_for(id)
    }

    /// 关闭阶段安全兜底：把仍非最终态（Stopping/Starting/runtime Some/desired Running）的条目强制
    /// `finish_stop(0)` 收尾并落盘 Stopped/desired Stopped/runtime None，补写 stop 审计。
    async fn force_finalize_shutdown(&self, actor: &RequestActor) {
        let entries: Vec<(uuid::Uuid, Arc<InstanceEntry>)> = {
            let table = self.table_read();
            table
                .order
                .iter()
                .filter_map(|id| table.entries.get(id).map(|entry| (*id, entry.clone())))
                .collect()
        };
        for (id, entry) in entries {
            let needs = {
                let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
                inner.state != InstanceState::Stopped
                    || inner.desired != DesiredState::Stopped
                    || inner.runtime.is_some()
            };
            if !needs {
                continue;
            }
            let _op = entry.op_lock.lock().await;
            let (was_active, name, runtime) = {
                let mut inner = entry.inner.write().unwrap_or_else(PoisonError::into_inner);
                let was_active = inner.state != InstanceState::Stopped
                    || inner.desired != DesiredState::Stopped
                    || inner.runtime.is_some();
                let runtime = inner.runtime.take();
                let name = inner.config.name.clone();
                inner.state = InstanceState::Stopped;
                inner.desired = DesiredState::Stopped;
                inner.last_error = None;
                inner.since = Utc::now();
                inner.runtime = None;
                (was_active, name, runtime)
            };
            if !was_active {
                continue;
            }
            if let Some(runtime) = runtime {
                runtime.runtime.clone().request_stop();
                runtime.cancel.cancel();
                let rt = runtime.runtime.clone();
                let _ = tokio::time::timeout(Duration::from_secs(2), async move {
                    rt.finish_stop(Duration::ZERO).await;
                    let _ = runtime.join.await;
                })
                .await;
            }
            {
                let _topology = self.inner.topology_lock.lock().await;
                let _persist = self.inner.persist_lock.lock().await;
                let config = {
                    let inner = entry.inner.read().unwrap_or_else(PoisonError::into_inner);
                    inner.config.clone()
                };
                if let Err(error) = self.persist_one_locked(id, &config, DesiredState::Stopped) {
                    tracing::warn!(%id, error = %error, "关闭兜底持久化失败");
                }
            }
            if let Err(error) = self
                .audit(
                    actor,
                    AuditAction::InstanceStop,
                    id,
                    AuditResult::Success,
                    json!({"name": name}),
                )
                .await
            {
                tracing::warn!(%id, error = %error, "关闭兜底审计写入失败");
            }
        }
    }

    /// architecture §2.4 并行关闭全部实例：先置门控阻止 auto_resume 后续启动；所有实例并发执行
    /// R-41 stop（共享 `budget` 预算，默认调用方传 10s），到点强制取消/finish_stop 并做最终一致性
    /// 扫描，保证每个实例最终 Stopped/desired Stopped/runtime None。返回每个实例的停止结果。
    pub async fn shutdown_all(
        &self,
        actor: &RequestActor,
        budget: Duration,
    ) -> Vec<(uuid::Uuid, Result<InstanceView, ApiError>)> {
        self.begin_shutdown();
        let ids: Vec<uuid::Uuid> = self.list().into_iter().map(|view| view.config.id).collect();
        let deadline = Instant::now() + budget;
        let mut set: tokio::task::JoinSet<(uuid::Uuid, Result<InstanceView, ApiError>)> =
            tokio::task::JoinSet::new();
        for id in ids {
            let manager = self.clone();
            let actor = actor.clone();
            set.spawn(async move {
                let result = manager.shutdown_entry(id, &actor, deadline).await;
                (id, result)
            });
        }
        let mut results = Vec::new();
        {
            let wait = async {
                while let Some(joined) = set.join_next().await {
                    match joined {
                        Ok(pair) => results.push(pair),
                        Err(error) => tracing::warn!(error = %error, "实例关闭任务异常退出"),
                    }
                }
            };
            let remaining = deadline.saturating_duration_since(Instant::now());
            if tokio::time::timeout(remaining.max(Duration::from_millis(1)), wait)
                .await
                .is_err()
            {
                tracing::warn!(
                    budget_ms = budget.as_millis(),
                    "并行停止实例超过关闭预算，强制取消并收尾剩余任务"
                );
                set.abort_all();
                while set.join_next().await.is_some() {}
            }
        }
        self.force_finalize_shutdown(actor).await;
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_store::{ConfigStore, RuntimeConfigEffects};
    use httpx_metrics::MetricsSettings;
    use httpx_types::{InstanceCreate, ServerConfig};
    use serde_json::json;
    use std::path::Path;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-wp10-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn free_port() -> u16 {
        let listener = StdTcpListener::bind(("127.0.0.1", 0)).expect("ephemeral bind");
        listener.local_addr().expect("addr").port()
    }

    fn test_services(dir: &Path) -> (ServerTlsMaterial, Arc<MetricsService>, AuditStore) {
        let tls =
            httpx_tls::load_or_generate_server_tls(None, None, &dir.join("tls")).expect("tls");
        let cancel = CancellationToken::new();
        let metrics = Arc::new(MetricsService::start(
            || MetricsSettings {
                enabled: true,
                interval_seconds: 3600,
                ..MetricsSettings::default()
            },
            dir.join("metrics.db"),
            cancel,
        ));
        let audit = AuditStore::open(dir.join("audit.jsonl")).expect("audit");
        (tls, metrics, audit)
    }

    fn create_req(name: &str, proxy_port: u16, tunnel_port: u16) -> InstanceCreate {
        let mut req = InstanceCreate {
            name: name.to_owned(),
            proxy_port,
            tunnel_port,
            target_scheme: Default::default(),
            target_host: "127.0.0.1".to_owned(),
            target_port: 18080,
            ip_whitelist: Vec::new(),
            tunnel_ip_whitelist: Vec::new(),
            compression_level: 12,
            tunnel_token: None,
            max_request_body_bytes: 67_108_864,
            max_concurrent_requests: 1024,
            heartbeat_interval_seconds: 30,
            target_connect_timeout_ms: 10_000,
            target_response_header_timeout_ms: 60_000,
            target_tls_insecure: false,
        };
        req.proxy_port = proxy_port;
        req.tunnel_port = tunnel_port;
        req
    }

    fn load_manager(dir: &Path) -> InstanceManager {
        let (tls, metrics, audit) = test_services(dir);
        let (manager, warnings) = InstanceManager::load_or_initialize(
            dir,
            tls,
            metrics,
            audit,
            fixed_admin_ports(9443, 9443),
        )
        .expect("load manager");
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        manager
    }

    #[tokio::test]
    async fn crud_conflicts_patch_running_rules_delete_and_persistence() {
        let dir = temp_dir("crud");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let req = create_req("api-a", free_port(), free_port());
        let view = manager.create(req.clone(), &actor).await.expect("create");
        assert_eq!(view.config.name, "api-a");
        assert_eq!(view.desired_state, DesiredState::Stopped);
        assert_eq!(view.status.state, InstanceState::Stopped);
        assert_eq!(view.status.connected_clients, 0);
        assert_eq!(view.config.tunnel_token.len(), 43);
        let id = view.config.id;
        assert_eq!(manager.list().len(), 1);
        assert_eq!(manager.get(id).expect("get").config.id, id);

        // name/port conflicts 409; adminPort conflict too.
        let mut conflict = req.clone();
        conflict.proxy_port = free_port();
        conflict.tunnel_port = free_port();
        let error = manager
            .create(conflict, &actor)
            .await
            .expect_err("name conflict");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "NAME_CONFLICT");
        let mut port_conflict = create_req("api-b", view.config.proxy_port, free_port());
        let error = manager
            .create(port_conflict.clone(), &actor)
            .await
            .expect_err("port conflict");
        assert_eq!(error.code, "PORT_CONFLICT");
        port_conflict.proxy_port = 9443;
        port_conflict.tunnel_port = free_port();
        let error = manager
            .create(port_conflict, &actor)
            .await
            .expect_err("admin conflict");
        assert_eq!(error.code, "PORT_CONFLICT");

        // hot patch stopped: persists and updates config; no-op returns same view no audit.
        let audit_before = manager.inner.audit.len().await;
        let patch = InstancePatch {
            name: Some("api-renamed".to_owned()),
            ..InstancePatch::default()
        };
        let patched = manager.patch(id, &patch, &actor).await.expect("patch");
        assert_eq!(patched.config.name, "api-renamed");
        assert_eq!(manager.inner.audit.len().await, audit_before + 1);
        let audit_before = manager.inner.audit.len().await;
        let same = manager.patch(id, &patch, &actor).await.expect("noop patch");
        assert_eq!(same.config.name, "api-renamed");
        assert_eq!(
            manager.inner.audit.len().await,
            audit_before,
            "no-change patch must not audit"
        );
        // persisted file reloads with same id/name/token.
        let (tls, metrics, audit) = test_services(&dir.join("reload-services"));
        let (reloaded, warnings) = InstanceManager::load_or_initialize(
            &dir,
            tls,
            metrics,
            audit,
            fixed_admin_ports(9443, 9443),
        )
        .expect("reload instances");
        assert!(warnings.is_empty());
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(
            reloaded.get(id).expect("reloaded get").config.name,
            "api-renamed"
        );
        assert_eq!(
            reloaded.get(id).expect("reloaded get").config.tunnel_token,
            view.config.tunnel_token
        );
        drop(manager);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn start_stop_release_ports_bind_failure_atomic_and_delete_running_rejected() {
        let dir = temp_dir("lifecycle");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let proxy_port = free_port();
        let tunnel_port = free_port();
        let view = manager
            .create(create_req("life", proxy_port, tunnel_port), &actor)
            .await
            .expect("create");
        let id = view.config.id;
        let started = manager.start(id, &actor).await.expect("start");
        assert_eq!(started.status.state, InstanceState::Running);
        assert_eq!(started.desired_state, DesiredState::Running);
        assert_eq!(started.status.connected_clients, 0);
        let idem = manager.start(id, &actor).await.expect("idempotent start");
        assert_eq!(idem.status.since, started.status.since);
        // running structural patch rejected whole request; hot patch accepted.
        let structural = InstancePatch {
            proxy_port: Some(free_port()),
            ..InstancePatch::default()
        };
        let error = manager
            .patch(id, &structural, &actor)
            .await
            .expect_err("structural while running");
        assert_eq!(error.code, "INSTANCE_RUNNING");
        assert_eq!(manager.get(id).expect("get").config.proxy_port, proxy_port);
        let hot = InstancePatch {
            name: Some("hot-name".to_owned()),
            compression_level: Some(9),
            ..InstancePatch::default()
        };
        let patched = manager
            .patch(id, &hot, &actor)
            .await
            .expect("hot patch running");
        assert_eq!(patched.config.name, "hot-name");
        assert_eq!(patched.config.compression_level, 9);
        assert_eq!(patched.status.state, InstanceState::Running);
        // delete running → 409.
        let error = manager
            .delete(id, &actor)
            .await
            .expect_err("delete running");
        assert_eq!(error.code, "INSTANCE_RUNNING");
        // rotate running → new token, still running.
        let rotated = manager.rotate_token(id, &actor).await.expect("rotate");
        assert_eq!(rotated.config.tunnel_token.len(), 43);
        assert_ne!(rotated.config.tunnel_token, view.config.tunnel_token);
        assert_eq!(rotated.status.state, InstanceState::Running);
        // audit detail never contains token.
        let audit_text = fs::read_to_string(manager.inner.audit.path()).expect("audit text");
        assert!(!audit_text.contains(&view.config.tunnel_token));
        assert!(!audit_text.contains(&rotated.config.tunnel_token));

        // stop → ports released; immediate re-bind succeeds; idempotent stop does not change since.
        let stopped = manager.stop(id, &actor).await.expect("stop");
        assert_eq!(stopped.status.state, InstanceState::Stopped);
        assert_eq!(stopped.desired_state, DesiredState::Stopped);
        assert_eq!(stopped.status.connected_clients, 0);
        assert!(
            StdTcpListener::bind(("127.0.0.1", proxy_port)).is_ok(),
            "proxy port released after stop"
        );
        assert!(
            StdTcpListener::bind(("127.0.0.1", tunnel_port)).is_ok(),
            "tunnel port released after stop"
        );
        let stopped_again = manager.stop(id, &actor).await.expect("idempotent stop");
        assert_eq!(stopped_again.status.since, stopped.status.since);
        // restart succeeds immediately after stop.
        let restarted = manager.start(id, &actor).await.expect("restart");
        assert_eq!(restarted.status.state, InstanceState::Running);
        manager.stop(id, &actor).await.expect("stop before delete");
        manager.delete(id, &actor).await.expect("delete stopped");
        assert!(manager.get(id).is_err());

        // Bind failure: occupy the port with a dual-stack listener; start must report PORT_IN_USE.
        let (_occupied, occupied_port) = occupy_ipv6_dual_stack();
        let view2 = manager
            .create(create_req("blocked", occupied_port, free_port()), &actor)
            .await
            .expect("create blocked");
        let id2 = view2.config.id;
        let error = manager.start(id2, &actor).await.expect_err("port in use");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "PORT_IN_USE");
        let after_fail = manager.get(id2).expect("get after failure");
        assert_eq!(after_fail.status.state, InstanceState::Stopped);
        assert_eq!(after_fail.desired_state, DesiredState::Stopped);
        assert!(after_fail
            .status
            .last_error
            .as_deref()
            .is_some_and(|message| message.contains("PORT_IN_USE")));
        drop(_occupied);
        let recovered = manager
            .start(id2, &actor)
            .await
            .expect("start after release");
        assert_eq!(recovered.status.state, InstanceState::Running);
        manager.stop(id2, &actor).await.expect("stop blocked");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn persist_failure_does_not_commit_and_auto_resume_isolates_failures_in_order() {
        let dir = temp_dir("resume");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let view = manager
            .create(create_req("one", free_port(), free_port()), &actor)
            .await
            .expect("create");
        let id = view.config.id;
        // Force persistence failure: replace instances.json with a directory.
        let path = dir.join(INSTANCES_JSON_FILE);
        fs::remove_file(&path).expect("remove instances file");
        fs::create_dir_all(path.join("child")).expect("blocking dir");
        let error = manager
            .patch(
                id,
                &InstancePatch {
                    name: Some("changed".to_owned()),
                    ..InstancePatch::default()
                },
                &actor,
            )
            .await
            .expect_err("persist failure");
        assert_eq!(error.status, 500);
        assert_eq!(
            manager.get(id).expect("get").config.name,
            "one",
            "failed persist must not commit memory"
        );
        // restore path and confirm operation works.
        fs::remove_dir_all(&path).expect("remove blocking dir");
        let patched = manager
            .patch(
                id,
                &InstancePatch {
                    name: Some("changed".to_owned()),
                    ..InstancePatch::default()
                },
                &actor,
            )
            .await
            .expect("patch after restore");
        assert_eq!(patched.config.name, "changed");
        drop(manager);

        // Seed instances.json with desired running entries: first has occupied port -> failure isolated;
        // second valid -> starts successfully; order preserved and first desired remains Running.
        let dir2 = temp_dir("resume2");
        let (_occupied, blocked_port) = occupy_ipv6_dual_stack();
        let good_proxy = free_port();
        let good_tunnel = free_port();
        let (cfg_a, cfg_b) = {
            let (tls, metrics, audit) = test_services(&dir2.join("seed"));
            let (m, _) = InstanceManager::load_or_initialize(
                &dir2,
                tls,
                metrics,
                audit,
                fixed_admin_ports(9443, 9443),
            )
            .expect("seed manager");
            let a = m
                .create(create_req("first", blocked_port, free_port()), &actor)
                .await
                .expect("a");
            let b = m
                .create(create_req("second", good_proxy, good_tunnel), &actor)
                .await
                .expect("b");
            (a.config, b.config)
        };
        let desired_file = serialize_entries(&[
            (cfg_a.clone(), DesiredState::Running),
            (cfg_b.clone(), DesiredState::Running),
        ]);
        fs::write(dir2.join(INSTANCES_JSON_FILE), desired_file).expect("seed desired running");
        let (tls, metrics, audit) = test_services(&dir2.join("services"));
        let (m2, warnings) = InstanceManager::load_or_initialize(
            &dir2,
            tls,
            metrics,
            audit,
            fixed_admin_ports(9443, 9443),
        )
        .expect("load resume");
        assert!(warnings.is_empty());
        assert_eq!(
            m2.list()
                .iter()
                .map(|view| view.config.name.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );
        let results = m2.auto_resume().await;
        assert_eq!(results.len(), 2);
        assert!(matches!(&results[0].1, Err(error) if error.code == "PORT_IN_USE"));
        assert!(matches!(&results[1].1, Ok(view) if view.status.state == InstanceState::Running));
        let first = m2.get(cfg_a.id).expect("first");
        assert_eq!(first.status.state, InstanceState::Stopped);
        assert_eq!(
            first.desired_state,
            DesiredState::Running,
            "auto-resume failure keeps desired running"
        );
        assert!(first
            .status
            .last_error
            .as_deref()
            .is_some_and(|m| m.contains("PORT_IN_USE")));
        let second = m2.get(cfg_b.id).expect("second");
        assert_eq!(second.status.state, InstanceState::Running);
        m2.stop(cfg_b.id, &actor).await.expect("stop second");
        let _ = fs::remove_dir_all(&dir2);
    }

    #[tokio::test]
    async fn invalid_instances_file_is_rejected_and_unknown_fields_only_warn() {
        let dir = temp_dir("invalid");
        let path = dir.join(INSTANCES_JSON_FILE);
        for (label, contents) in [
            ("bad-json", "not json"),
            ("bad-version", r#"{"version":2,"instances":[]}"#),
            ("missing-array", r#"{"version":1}"#),
            (
                "duplicate-name",
                r#"{"version":1,"instances":[{"id":"00000000-0000-4000-8000-000000000001","name":"dup","proxyPort":21001,"tunnelPort":21002,"targetHost":"127.0.0.1","targetPort":18080,"ipWhitelist":[],"compressionLevel":12,"tunnelToken":"abcdefghijklmnop","maxRequestBodyBytes":67108864,"maxConcurrentRequests":1024,"heartbeatIntervalSeconds":30,"targetConnectTimeoutMs":10000,"targetResponseHeaderTimeoutMs":60000,"targetTlsInsecure":false,"desiredState":"stopped"},{"id":"00000000-0000-4000-8000-000000000002","name":"DUP","proxyPort":21003,"tunnelPort":21004,"targetHost":"127.0.0.1","targetPort":18080,"ipWhitelist":[],"compressionLevel":12,"tunnelToken":"abcdefghijklmnop","maxRequestBodyBytes":67108864,"maxConcurrentRequests":1024,"heartbeatIntervalSeconds":30,"targetConnectTimeoutMs":10000,"targetResponseHeaderTimeoutMs":60000,"targetTlsInsecure":false,"desiredState":"stopped"}]}"#,
            ),
            (
                "admin-port-conflict",
                r#"{"version":1,"instances":[{"id":"00000000-0000-4000-8000-000000000003","name":"a","proxyPort":9443,"tunnelPort":21006,"targetHost":"127.0.0.1","targetPort":18080,"ipWhitelist":[],"compressionLevel":12,"tunnelToken":"abcdefghijklmnop","maxRequestBodyBytes":67108864,"maxConcurrentRequests":1024,"heartbeatIntervalSeconds":30,"targetConnectTimeoutMs":10000,"targetResponseHeaderTimeoutMs":60000,"targetTlsInsecure":false,"desiredState":"stopped"}]}"#,
            ),
        ] {
            fs::write(&path, contents).expect("write invalid file");
            let (tls, metrics, audit) = test_services(&dir.join(label));
            let result = InstanceManager::load_or_initialize(
                &dir,
                tls,
                metrics,
                audit,
                fixed_admin_ports(9443, 9443),
            );
            assert!(result.is_err(), "case {label} must fail strict load");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ipv6_degradation_is_limited_to_addr_not_available_and_unsupported() {
        for kind in [
            std::io::ErrorKind::AddrNotAvailable,
            std::io::ErrorKind::Unsupported,
        ] {
            assert!(is_ipv6_unavailable(&io::Error::from(kind)), "{kind:?}");
        }
        for kind in [
            std::io::ErrorKind::AddrInUse,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::Other,
        ] {
            assert!(!is_ipv6_unavailable(&io::Error::from(kind)), "{kind:?}");
        }
    }

    fn ipv6_loopback_available() -> bool {
        let addr: SocketAddr = "[::1]:0".parse().expect("ipv6 loopback");
        StdTcpListener::bind(addr).is_ok()
    }

    /// 占位监听：IPv6 双栈 [::]:port (v6only=false)，与实例监听互斥，稳定触发 AddrInUse。
    fn occupy_ipv6_dual_stack() -> (Socket, u16) {
        let socket =
            Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP)).expect("v6 socket");
        socket.set_only_v6(false).expect("dual stack");
        socket.set_reuse_address(false).expect("reuse false");
        socket
            .bind(&SocketAddr::from(([0u16; 8], 0)).into())
            .expect("bind occupied dual stack");
        socket.listen(16).expect("listen occupied");
        let port = socket
            .local_addr()
            .expect("occupied addr")
            .as_socket_ipv6()
            .expect("v6 addr")
            .port();
        (socket, port)
    }

    #[tokio::test]
    async fn dual_stack_socket_accepts_ipv4_and_ipv6_and_ipv6_only_occupancy_fails_without_leak() {
        let dir = temp_dir("dualstack");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let proxy_port = free_port();
        let tunnel_port = free_port();
        let view = manager
            .create(create_req("dual", proxy_port, tunnel_port), &actor)
            .await
            .expect("create");
        let id = view.config.id;
        manager.start(id, &actor).await.expect("start dual stack");
        // 真实 TCP 连接：IPv4 环回与 IPv6 环回均应被同一双栈 listener 接受。
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", proxy_port)).is_ok(),
            "IPv4 proxy connect"
        );
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", tunnel_port)).is_ok(),
            "IPv4 tunnel connect"
        );
        if ipv6_loopback_available() {
            assert!(
                std::net::TcpStream::connect(("::1", proxy_port)).is_ok(),
                "IPv6 proxy connect"
            );
            assert!(
                std::net::TcpStream::connect(("::1", tunnel_port)).is_ok(),
                "IPv6 tunnel connect"
            );
        }
        manager.stop(id, &actor).await.expect("stop dual stack");
        manager.delete(id, &actor).await.expect("delete dual stack");

        // IPv6-only 占位：双栈 bind 返回 AddrInUse（非降级错误）→ 409 PORT_IN_USE，且另一端口不得泄漏。
        let (occupied_socket, occupied_port) = occupy_ipv6_dual_stack();
        let tunnel_free = free_port();
        let blocked = manager
            .create(
                create_req("v6-occupied", occupied_port, tunnel_free),
                &actor,
            )
            .await
            .expect("create blocked v6");
        let error = manager
            .start(blocked.config.id, &actor)
            .await
            .expect_err("IPv6-only occupied must fail, not degrade");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "PORT_IN_USE");
        let after = manager.get(blocked.config.id).expect("get blocked");
        assert_eq!(after.status.state, InstanceState::Stopped);
        assert!(after
            .status
            .last_error
            .as_deref()
            .is_some_and(|message| message.contains("PORT_IN_USE")));
        // tunnel listener 尚未绑定（proxy 先失败）→ 可立即 bind，无半开泄漏。
        assert!(
            StdTcpListener::bind(("0.0.0.0", tunnel_free)).is_ok(),
            "tunnel port must not leak after proxy bind failure"
        );
        drop(occupied_socket);
        let started = manager
            .start(blocked.config.id, &actor)
            .await
            .expect("start after v6 release");
        assert_eq!(started.status.state, InstanceState::Running);
        manager
            .stop(blocked.config.id, &actor)
            .await
            .expect("stop recovered");

        // tunnel 端口被 IPv6-only 占用：proxy 绑定成功后 tunnel 失败 → proxy 必须原子释放。
        let (occupied_tunnel, occupied_tunnel_port) = occupy_ipv6_dual_stack();
        let proxy_free = free_port();
        let blocked2 = manager
            .create(
                create_req("v6-tunnel-occupied", proxy_free, occupied_tunnel_port),
                &actor,
            )
            .await
            .expect("create blocked tunnel");
        let error = manager
            .start(blocked2.config.id, &actor)
            .await
            .expect_err("occupied tunnel must fail");
        assert_eq!(error.code, "PORT_IN_USE");
        assert!(
            StdTcpListener::bind(("0.0.0.0", proxy_free)).is_ok(),
            "proxy listener must be dropped when tunnel bind fails"
        );
        drop(occupied_tunnel);
        manager
            .start(blocked2.config.id, &actor)
            .await
            .expect("start after tunnel release");
        manager
            .stop(blocked2.config.id, &actor)
            .await
            .expect("stop blocked2");
        let _ = fs::remove_dir_all(&dir);
    }

    fn reload_manager(dir: &Path, tag: &str) -> InstanceManager {
        let service_dir = dir.join(format!("reload-{tag}-{}", uuid::Uuid::new_v4().simple()));
        let (tls, metrics, audit) = test_services(&service_dir);
        let (manager, warnings) = InstanceManager::load_or_initialize(
            dir,
            tls,
            metrics,
            audit,
            fixed_admin_ports(9443, 9443),
        )
        .expect("reload manager");
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        manager
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_multi_instance_writes_are_transactional_and_survive_reload() {
        let dir = temp_dir("txn-concurrent");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let a = manager
            .create(create_req("alpha", free_port(), free_port()), &actor)
            .await
            .expect("a");
        let b = manager
            .create(create_req("beta", free_port(), free_port()), &actor)
            .await
            .expect("b");
        let (a_id, b_id) = (a.config.id, b.config.id);
        let (a_token, b_token) = (a.config.tunnel_token.clone(), b.config.tunnel_token.clone());
        let new_b_port = free_port();
        let c_proxy = free_port();
        let c_tunnel = free_port();
        let m1 = manager.clone();
        let m2 = manager.clone();
        let m3 = manager.clone();
        let m4 = manager.clone();
        let m5 = manager.clone();
        let t1 = tokio::spawn(async move {
            m1.patch(
                a_id,
                &InstancePatch {
                    name: Some("alpha-renamed".to_owned()),
                    compression_level: Some(7),
                    ..InstancePatch::default()
                },
                &RequestActor::admin("127.0.0.1"),
            )
            .await
        });
        let t2 = tokio::spawn(async move {
            m2.patch(
                b_id,
                &InstancePatch {
                    name: Some("beta-renamed".to_owned()),
                    proxy_port: Some(new_b_port),
                    ..InstancePatch::default()
                },
                &RequestActor::admin("127.0.0.1"),
            )
            .await
        });
        let t3 = tokio::spawn(async move {
            m3.create(
                create_req("gamma", c_proxy, c_tunnel),
                &RequestActor::admin("127.0.0.1"),
            )
            .await
        });
        let t4 = tokio::spawn(async move {
            m4.rotate_token(a_id, &RequestActor::admin("127.0.0.1"))
                .await
        });
        let t5 = tokio::spawn(async move {
            m5.rotate_token(b_id, &RequestActor::admin("127.0.0.1"))
                .await
        });
        let r1 = t1.await.expect("join1").expect("patch a");
        let r2 = t2.await.expect("join2").expect("patch b");
        let r3 = t3.await.expect("join3").expect("create gamma");
        let r4 = t4.await.expect("join4").expect("rotate a");
        let r5 = t5.await.expect("join5").expect("rotate b");
        assert_eq!(r1.config.name, "alpha-renamed");
        assert_eq!(r1.config.compression_level, 7);
        assert_eq!(r2.config.name, "beta-renamed");
        assert_eq!(r2.config.proxy_port, new_b_port);
        assert_eq!(r3.config.name, "gamma");
        assert_ne!(r4.config.tunnel_token, a_token);
        assert_ne!(r4.config.tunnel_token, b_token);
        assert_ne!(r5.config.tunnel_token, b_token);
        assert_ne!(r4.config.tunnel_token, r5.config.tunnel_token);

        let memory: BTreeMap<uuid::Uuid, InstanceView> = manager
            .list()
            .into_iter()
            .map(|view| (view.config.id, view))
            .collect();
        let disk = reload_manager(&dir, "txn");
        let reloaded: BTreeMap<uuid::Uuid, InstanceView> = disk
            .list()
            .into_iter()
            .map(|view| (view.config.id, view))
            .collect();
        assert_eq!(memory.len(), 3);
        assert_eq!(
            reloaded.len(),
            3,
            "all three writes persisted without lost updates"
        );
        for (id, mem) in &memory {
            let on_disk = reloaded
                .get(id)
                .unwrap_or_else(|| panic!("missing reloaded id {id}"));
            assert_eq!(on_disk.config.name, mem.config.name);
            assert_eq!(
                on_disk.config.compression_level,
                mem.config.compression_level
            );
            assert_eq!(on_disk.config.proxy_port, mem.config.proxy_port);
            assert_eq!(on_disk.config.tunnel_port, mem.config.tunnel_port);
            assert_eq!(
                on_disk.config.tunnel_token, mem.config.tunnel_token,
                "rotated token must survive restart"
            );
        }
        // 无重复端口。
        let mut ports = Vec::new();
        for view in reloaded.values() {
            ports.push(view.config.proxy_port);
            ports.push(view.config.tunnel_port);
        }
        let unique: HashSet<u16> = ports.iter().copied().collect();
        assert_eq!(
            unique.len(),
            ports.len(),
            "no duplicate ports after concurrent writes"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn shared_topology_lock_serializes_admin_port_with_instance_create_and_patch() {
        let dir = temp_dir("topology");
        let actor = RequestActor::admin("127.0.0.1");
        let config = ConfigStore::new_for_runtime(
            ServerConfig::default(),
            dir.clone(),
            dir.join("web"),
            None,
            None,
        );
        let (tls, metrics, audit) = test_services(&dir.join("svc"));
        let admin_ports: AdminPortProvider = {
            let config = config.clone();
            Arc::new(move || (config.effective_admin_port(), config.values().admin_port))
        };
        let (manager, warnings) = InstanceManager::load_or_initialize_with_topology(
            &dir,
            tls,
            metrics,
            audit,
            admin_ports,
            config.topology_lock(),
        )
        .expect("load with shared topology");
        assert!(warnings.is_empty());
        let ports_manager = manager.clone();
        config.set_effects(Arc::new(RuntimeConfigEffects {
            instance_ports: Some(Arc::new(move || {
                ports_manager
                    .list()
                    .iter()
                    .flat_map(|view| [view.config.proxy_port, view.config.tunnel_port])
                    .collect()
            })),
            ..RuntimeConfigEffects::default()
        }));

        // 并发 adminPort=P 与 create(proxyPort=P)：恰好一个成功，另一个 409 PORT_CONFLICT。
        let race_port = free_port();
        let body = json!({"adminPort": race_port});
        let req = create_req("race-create", race_port, free_port());
        let (patch_result, create_result) = tokio::join!(
            config.patch(&body, "admin", "127.0.0.1"),
            manager.create(req, &actor)
        );
        assert!(
            patch_result.is_ok() ^ create_result.is_ok(),
            "exactly one of adminPort patch/create must win: patch={patch_result:?} create={create_result:?}"
        );
        let loser = match (&patch_result, &create_result) {
            (Err(error), _) => error,
            (_, Err(error)) => error,
            _ => unreachable!(),
        };
        assert_eq!(loser.status, 409);
        assert_eq!(loser.code, "PORT_CONFLICT");
        let saved: ServerConfig = serde_json::from_str(
            &fs::read_to_string(dir.join("server.json")).expect("server.json exists"),
        )
        .expect("server json");
        let instances = reload_manager(&dir, "topology-create");
        assert!(
            !instances
                .list()
                .iter()
                .any(|view| [view.config.proxy_port, view.config.tunnel_port]
                    .contains(&saved.admin_port)),
            "persisted adminPort must not conflict with persisted instances"
        );

        // 确保有一个实例 A 供 patch 改端口竞态使用。
        let existing = manager.list();
        let a_id = if let Some(view) = existing.first() {
            view.config.id
        } else {
            manager
                .create(
                    create_req("existing", free_port(), free_port()),
                    &RequestActor::admin("127.0.0.1"),
                )
                .await
                .expect("create existing")
                .config
                .id
        };
        let race_port2 = free_port();
        let body2 = json!({"adminPort": race_port2});
        let patch_req = InstancePatch {
            proxy_port: Some(race_port2),
            ..InstancePatch::default()
        };
        let (config_result, instance_result) = tokio::join!(
            config.patch(&body2, "admin", "127.0.0.1"),
            manager.patch(a_id, &patch_req, &actor)
        );
        assert!(
            config_result.is_ok() ^ instance_result.is_ok(),
            "exactly one of adminPort patch/instance port patch must win: config={config_result:?} instance={instance_result:?}"
        );
        let loser = match (&config_result, &instance_result) {
            (Err(error), _) => error,
            (_, Err(error)) => error,
            _ => unreachable!(),
        };
        assert_eq!(loser.code, "PORT_CONFLICT");
        let saved: ServerConfig = serde_json::from_str(
            &fs::read_to_string(dir.join("server.json")).expect("server.json exists"),
        )
        .expect("server json");
        let reloaded = reload_manager(&dir, "topology-patch");
        assert!(
            !reloaded
                .list()
                .iter()
                .any(|view| [view.config.proxy_port, view.config.tunnel_port]
                    .contains(&saved.admin_port)),
            "after patch race persisted adminPort must not conflict with persisted instance ports"
        );

        // 非端口字段并发不受影响：logLevel 配置与创建新实例可同时成功。
        let non_port_req = create_req("non-port", free_port(), free_port());
        let log_body = json!({"logLevel": "debug"});
        let (config_result, instance_result) = tokio::join!(
            config.patch(&log_body, "admin", "127.0.0.1"),
            manager.create(non_port_req, &actor)
        );
        config_result.expect("non-port config patch");
        instance_result.expect("non-port concurrent create");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn patch_tunnel_token_emits_update_changed_and_rotate_audits_without_tokens() {
        let dir = temp_dir("d02-token-audit");
        let manager = load_manager(&dir);
        let actor = RequestActor::admin("127.0.0.1");
        let view = manager
            .create(create_req("token-audit", free_port(), free_port()), &actor)
            .await
            .expect("create");
        let old_token = view.config.tunnel_token.clone();
        let new_token = "patched-token-QA-0123456789abcdef".to_owned();
        let patched = manager
            .patch(
                view.config.id,
                &InstancePatch {
                    tunnel_token: Some(new_token.clone()),
                    ..InstancePatch::default()
                },
                &actor,
            )
            .await
            .expect("patch token");
        assert_eq!(patched.config.tunnel_token, new_token);
        let target = format!("instance:{}", view.config.id);
        let audit_text = fs::read_to_string(manager.inner.audit.path()).expect("audit file");
        let events: Vec<Value> = audit_text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect();
        let updates: Vec<&Value> = events
            .iter()
            .filter(|event| event["action"] == "instance.update" && event["target"] == target)
            .collect();
        assert_eq!(updates.len(), 1, "one instance.update audit");
        let detail = &updates[0]["detail"];
        assert!(detail["changedFields"]
            .as_array()
            .is_some_and(|fields| fields.iter().any(|field| field == "tunnelToken")));
        assert_eq!(
            detail["tunnelToken"], "changed",
            "must be non-secret sentinel"
        );
        assert_ne!(detail["tunnelToken"], "***");
        assert_eq!(updates[0]["actor"], "admin");
        assert_eq!(updates[0]["sourceIp"], "127.0.0.1");
        assert_eq!(updates[0]["result"], "success");
        let rotates: Vec<&Value> = events
            .iter()
            .filter(|event| event["action"] == "instance.token.rotate" && event["target"] == target)
            .collect();
        assert_eq!(rotates.len(), 1, "PATCH token adds one rotate audit");
        assert_eq!(rotates[0]["detail"], json!({"rotated": true}));
        assert_eq!(rotates[0]["actor"], "admin");
        assert_eq!(rotates[0]["sourceIp"], "127.0.0.1");
        assert_eq!(rotates[0]["result"], "success");
        assert!(
            !audit_text.contains(&old_token),
            "old token must not leak to audit"
        );
        assert!(
            !audit_text.contains(&new_token),
            "new token must not leak to audit"
        );

        // Explicit POST token/rotate must keep emitting exactly one rotate audit (no duplicate update).
        let explicitly_rotated = manager
            .rotate_token(view.config.id, &actor)
            .await
            .expect("explicit rotate");
        assert_ne!(explicitly_rotated.config.tunnel_token, new_token);
        let audit_text = fs::read_to_string(manager.inner.audit.path()).expect("audit file");
        let events: Vec<Value> = audit_text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect();
        let updates_after = events
            .iter()
            .filter(|event| event["action"] == "instance.update" && event["target"] == target)
            .count();
        let rotates_after = events
            .iter()
            .filter(|event| event["action"] == "instance.token.rotate" && event["target"] == target)
            .count();
        assert_eq!(updates_after, 1);
        assert_eq!(rotates_after, 2, "one PATCH-induced + one explicit rotate");
        assert!(!audit_text.contains(&explicitly_rotated.config.tunnel_token));
        let _ = fs::remove_dir_all(&dir);
    }

    /// QA-PROXY-01：只有 4 个请求级 AUTH_OK 快照字段实际变化才触发既有客户端重连；
    /// compressionLevel/heartbeatIntervalSeconds（连接级 K-07）与 ipWhitelist/maxConcurrentRequests/
    /// name（服务端每请求即时读取）不触发；tunnelToken 仍走独立的 token_changed 断连/审计路径。
    #[test]
    fn client_auth_snapshot_fields_drive_reconnect_only_for_request_scoped_fields() {
        let fields = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<String>>()
        };
        for field in [
            "targetTlsInsecure",
            "targetConnectTimeoutMs",
            "targetResponseHeaderTimeoutMs",
            "maxRequestBodyBytes",
        ] {
            assert!(
                client_reconnect_required(&fields(&[field])),
                "{field} alone must force client reconnect"
            );
            assert!(
                client_reconnect_required(&fields(&["name", "compressionLevel", field])),
                "{field} mixed with connection-scoped fields must still force reconnect"
            );
        }
        // 连接级与即时读取字段单独/组合变化绝不触发断连。
        for field in [
            "compressionLevel",
            "heartbeatIntervalSeconds",
            "ipWhitelist",
            "tunnelIpWhitelist",
            "maxConcurrentRequests",
            "name",
            "tunnelToken",
            "targetScheme",
            "targetHost",
            "targetPort",
            "proxyPort",
            "tunnelPort",
        ] {
            assert!(
                !client_reconnect_required(&fields(&[field])),
                "{field} must not force client reconnect"
            );
        }
        assert!(!client_reconnect_required(&fields(&[])));
        assert!(!client_reconnect_required(&fields(&[
            "compressionLevel",
            "heartbeatIntervalSeconds",
            "ipWhitelist",
            "tunnelIpWhitelist",
            "maxConcurrentRequests",
            "name",
        ])));
        // token 有独立断连/rotate 审计路径；与本集合同时变化时调用点用 OR 只关闭一次。
        assert!(client_reconnect_required(&fields(&[
            "tunnelToken",
            "maxRequestBodyBytes"
        ])));
        // 4 字段集合与 INSTANCE_CONFIG_FIELDS 的字段名逐一对应（防拼写漂移导致静默不触发）。
        for field in CLIENT_AUTH_SNAPSHOT_FIELDS {
            assert!(
                INSTANCE_CONFIG_FIELDS.contains(&field),
                "{field} must be an instance config field"
            );
        }
        assert_eq!(CLIENT_AUTH_SNAPSHOT_FIELDS.len(), 4);
    }

    /// D03：`instance.start` 失败审计 detail 在 errorCode/field/name 之外带安全可读 reason
    /// （静态错误描述，不含堆栈/源码路径/令牌/口令/请求体）。
    #[test]
    fn port_in_use_start_failure_audit_detail_has_safe_readable_reason() {
        let detail = port_in_use_audit_detail("audit-fail-start", "tunnelPort");
        assert_eq!(detail["name"], "audit-fail-start");
        assert_eq!(detail["errorCode"], "PORT_IN_USE");
        assert_eq!(detail["field"], "tunnelPort");
        let reason = detail["reason"].as_str().expect("reason must be a string");
        assert!(!reason.is_empty(), "reason must not be empty");
        assert!(reason.starts_with("port_in_use"), "reason={reason}");
        let serialized = detail.to_string();
        for forbidden in [
            "panicked at",
            ".rs:",
            "Traceback",
            "RUST_BACKTRACE",
            "PRIVATE KEY",
            "Liang12123",
            "password=",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "forbidden {forbidden} in audit detail {serialized}"
            );
        }
        // 第二个 start 失败分支（spawn_instance_servers 失败）使用同一安全 detail 构造。
        let spawn_detail = port_in_use_audit_detail("audit-fail-spawn", "proxyPort");
        assert_eq!(spawn_detail["field"], "proxyPort");
        assert!(spawn_detail["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty()));
    }
}
