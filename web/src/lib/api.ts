/**
 * 管理 API 客户端（同源相对路径 `/api/...`）。
 *
 * 约定（architecture §10.5 / api-contract.md）：
 * - 所有请求走同源相对路径，`credentials: "same-origin"`，不硬编码主机或端口。
 * - 状态变更请求由调用方传入 `csrfToken`（来自内存中的 AuthContext），写入 `X-CSRF-Token`。
 * - 非 2xx 响应解析错误信封并抛出 `ApiClientError`（含 status / code / message / details / raw）。
 * - 除登录、会话探测、登出外，任意 API 返回 401 时触发全局认证失效回调（AuthContext 清空状态并跳转登录页）。
 * - 网络错误、超时/取消、非 JSON 响应统一归一化为可读中文错误。
 * - 不把任何令牌 / 口令写入 localStorage、sessionStorage、IndexedDB、Cookie 或 URL。
 */

import type {
  AuditQuery,
  AuditResponse,
  BanInfo,
  BansResponse,
  ConfigView,
  ErrorDetail,
  ErrorEnvelope,
  HealthResponse,
  HttpMethod,
  Instance,
  InstanceCreate,
  InstanceListResponse,
  InstancePatch,
  LoginRequest,
  LoginResponse,
  LogsQuery,
  LogsResponse,
  MetricsHistoryQuery,
  MetricsHistoryResponse,
  MetricsSnapshot,
  ServerConfigPatch,
  SessionResponse,
} from "./types";

// ---------------------------------------------------------------------------
// 错误模型
// ---------------------------------------------------------------------------

export interface ApiClientErrorInit {
  status: number;
  code: string;
  message: string;
  details?: ErrorDetail[];
  raw?: unknown;
  /** 登录失败（401 INVALID_CREDENTIALS）时服务端附带的累计失败次数。 */
  failedCount?: number;
  /** 登录失败（401 INVALID_CREDENTIALS）时服务端附带的剩余尝试次数。 */
  remainingAttempts?: number;
  /** 登录触发/处于封禁（429 IP_BANNED）时服务端附带的封禁信息。 */
  ban?: BanInfo;
}

/**
 * 统一的 API 异常。
 *
 * - `status` 为 HTTP 状态码；网络不可达 / 取消 / 响应不可解析时为 `0`。
 * - `code` 为服务端 `error.code`，或前端补充的 `NETWORK_ERROR` / `INVALID_RESPONSE` / `ABORTED`。
 */
export class ApiClientError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details?: ErrorDetail[];
  readonly raw?: unknown;
  readonly failedCount?: number;
  readonly remainingAttempts?: number;
  readonly ban?: BanInfo;

  constructor(init: ApiClientErrorInit) {
    super(init.message);
    this.name = "ApiClientError";
    this.status = init.status;
    this.code = init.code;
    this.details = init.details;
    this.raw = init.raw;
    this.failedCount = init.failedCount;
    this.remainingAttempts = init.remainingAttempts;
    this.ban = init.ban;
    Object.setPrototypeOf(this, new.target.prototype);
  }

  /** 是否为网络层 / 响应格式类错误（无 HTTP 状态）。 */
  get isNetworkError(): boolean {
    return this.status === 0;
  }
}

export function isApiClientError(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError;
}

/** 被取消的请求（轮询卸载等场景）——调用方通常应忽略。 */
export function isAbortError(error: unknown): boolean {
  return error instanceof ApiClientError && error.code === "ABORTED";
}

/** 从任意异常提取可读中文消息。 */
export function getErrorMessage(error: unknown, fallback = "操作失败，请稍后重试"): string {
  if (error instanceof ApiClientError) return error.message || fallback;
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === "string" && error.trim().length > 0) return error;
  return fallback;
}

/** 从异常提取字段级错误明细（非校验类错误返回空数组）。 */
export function getErrorDetails(error: unknown): ErrorDetail[] {
  return error instanceof ApiClientError && error.details ? error.details : [];
}

// ---------------------------------------------------------------------------
// 全局 401 回调
// ---------------------------------------------------------------------------

type UnauthorizedHandler = (error: ApiClientError) => void;

let unauthorizedHandler: UnauthorizedHandler | null = null;

/**
 * 注册 / 注销全局 401 回调（AuthProvider 在挂载时注册，清空内存态并跳转 `/login`）。
 */
export function setUnauthorizedHandler(handler: UnauthorizedHandler | null): void {
  unauthorizedHandler = handler;
}

// ---------------------------------------------------------------------------
// 内部工具
// ---------------------------------------------------------------------------

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asFiniteNumber(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

const STATUS_FALLBACK_MESSAGES: Record<number, string> = {
  400: "请求参数有误，请检查后重试",
  401: "未登录或登录状态已失效，请重新登录",
  403: "没有执行该操作的权限（CSRF 校验失败），请刷新页面后重试",
  404: "请求的资源不存在",
  405: "请求方法不被允许",
  409: "请求与当前资源状态冲突",
  413: "请求体过大",
  422: "请求参数校验失败，请检查填写内容",
  429: "请求过于频繁，请稍后重试",
  500: "服务器内部错误，请稍后重试",
  502: "网关错误，请稍后重试",
  503: "服务暂不可用，请稍后重试",
  504: "网关超时，请稍后重试",
};

function statusFallbackMessage(status: number): string {
  const known = STATUS_FALLBACK_MESSAGES[status];
  if (known) return known;
  if (status >= 500) return `服务器错误（HTTP ${status}），请稍后重试`;
  return `请求失败（HTTP ${status}），请稍后重试`;
}

function sanitizeDetails(value: unknown): ErrorDetail[] | undefined {
  if (!Array.isArray(value)) return undefined;
  const details: ErrorDetail[] = [];
  for (const item of value) {
    if (!isRecord(item)) continue;
    const field = typeof item.field === "string" ? item.field : "";
    const message = typeof item.message === "string" ? item.message : "";
    if (field || message) details.push({ field, message });
  }
  return details.length > 0 ? details : undefined;
}

function parseBanInfo(raw: Record<string, unknown>): BanInfo | undefined {
  const failedCount = asFiniteNumber(raw.failedCount);
  if (failedCount === undefined) return undefined;
  return {
    ip: typeof raw.ip === "string" ? raw.ip : "",
    failedCount,
    permanent: raw.permanent === true,
    lockedUntil: typeof raw.lockedUntil === "string" ? raw.lockedUntil : null,
    retryAfterSeconds: asFiniteNumber(raw.retryAfterSeconds) ?? null,
  };
}

function buildHttpError(status: number, payload: unknown, text: string): ApiClientError {
  const envelope: ErrorEnvelope | null = isRecord(payload) && isRecord(payload.error) ? (payload as unknown as ErrorEnvelope) : null;
  const code = envelope && typeof envelope.error.code === "string" && envelope.error.code ? envelope.error.code : `HTTP_${status}`;
  const serverMessage = envelope && typeof envelope.error.message === "string" ? envelope.error.message.trim() : "";
  const top = isRecord(payload) ? payload : null;
  return new ApiClientError({
    status,
    code,
    message: serverMessage || statusFallbackMessage(status),
    details: envelope ? sanitizeDetails(envelope.error.details) : undefined,
    raw: payload !== undefined ? payload : text.slice(0, 1024),
    failedCount: top ? asFiniteNumber(top.failedCount) : undefined,
    remainingAttempts: top ? asFiniteNumber(top.remainingAttempts) : undefined,
    ban: top && isRecord(top.ban) ? parseBanInfo(top.ban) : undefined,
  });
}

// ---------------------------------------------------------------------------
// fetch 封装
// ---------------------------------------------------------------------------

export interface ApiFetchOptions {
  method?: HttpMethod;
  /** 请求体对象（自动 JSON 序列化并设置 Content-Type）。 */
  body?: unknown;
  /** 内存中的 CSRF token；状态变更请求必传。 */
  csrfToken?: string | null;
  signal?: AbortSignal;
  /** 跳过全局 401 处理（登录 / 会话探测 / 登出自行处理时使用）。 */
  skipAuthHandler?: boolean;
  /** 追加请求头（一般无需使用）。 */
  headers?: Record<string, string>;
}

/**
 * 发起同源管理 API 请求并解析 JSON 响应。
 *
 * @throws {ApiClientError} 非 2xx、网络错误、取消、或 2xx 但响应不是合法 JSON。
 */
export async function apiFetch<T>(path: string, options: ApiFetchOptions = {}): Promise<T> {
  const { method = "GET", body, csrfToken, signal, skipAuthHandler = false, headers: extraHeaders } = options;

  if (!path.startsWith("/api/")) {
    throw new ApiClientError({ status: 0, code: "BAD_REQUEST", message: "API 路径必须为同源相对路径（/api/...）" });
  }

  const headers: Record<string, string> = { Accept: "application/json", ...extraHeaders };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (csrfToken) headers["X-CSRF-Token"] = csrfToken;

  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: "same-origin",
      cache: "no-store",
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
  } catch (cause) {
    if (signal?.aborted || (cause instanceof DOMException && cause.name === "AbortError")) {
      throw new ApiClientError({ status: 0, code: "ABORTED", message: "请求已取消", raw: cause });
    }
    throw new ApiClientError({
      status: 0,
      code: "NETWORK_ERROR",
      message: "无法连接管理服务，请检查网络或服务状态后重试",
      raw: cause,
    });
  }

  let text: string;
  try {
    text = await response.text();
  } catch (cause) {
    throw new ApiClientError({
      status: 0,
      code: "NETWORK_ERROR",
      message: "读取服务端响应失败，请检查网络后重试",
      raw: cause,
    });
  }

  let payload: unknown = undefined;
  let parsed = false;
  if (text.length > 0) {
    try {
      payload = JSON.parse(text) as unknown;
      parsed = true;
    } catch {
      parsed = false;
    }
  }

  if (!response.ok) {
    const error = buildHttpError(response.status, parsed ? payload : undefined, text);
    if (response.status === 401 && !skipAuthHandler) {
      unauthorizedHandler?.(error);
    }
    throw error;
  }

  if (response.status === 204 || text.length === 0) {
    return undefined as T;
  }

  if (!parsed) {
    throw new ApiClientError({
      status: response.status,
      code: "INVALID_RESPONSE",
      message: "服务端响应格式异常，请稍后重试",
      raw: text.slice(0, 512),
    });
  }

  return payload as T;
}

// ---------------------------------------------------------------------------
// 查询串
// ---------------------------------------------------------------------------

export type QueryValue = string | number | boolean | null | undefined;

/** 序列化查询参数：跳过 undefined / null / 空字符串，键值均做 URL 编码。 */
export function buildQueryString(params: Record<string, QueryValue>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null) continue;
    if (typeof value === "string" && value.length === 0) continue;
    search.set(key, String(value));
  }
  const query = search.toString();
  return query ? `?${query}` : "";
}

function instancePath(id: string, suffix = ""): string {
  return `/api/instances/${encodeURIComponent(id)}${suffix}`;
}

// ---------------------------------------------------------------------------
// 端点封装（按资源分组）
// ---------------------------------------------------------------------------

/** 认证：`POST /api/auth/login`、`GET /api/auth/session`、`POST /api/auth/logout`。 */
export const authApi = {
  /** 登录（公共端点，免 CSRF；401 INVALID_CREDENTIALS / 429 IP_BANNED 不触发全局 401 回调）。 */
  login(body: LoginRequest): Promise<LoginResponse> {
    return apiFetch<LoginResponse>("/api/auth/login", { method: "POST", body, skipAuthHandler: true });
  },

  /** 查询当前会话（无/无效会话返回 401，由 AuthContext 自行处理）。 */
  session(): Promise<SessionResponse> {
    return apiFetch<SessionResponse>("/api/auth/session", { method: "GET", skipAuthHandler: true });
  },

  /** 注销当前会话（需 CSRF）；成功为 204 无体。 */
  logout(csrfToken: string | null): Promise<void> {
    return apiFetch<void>("/api/auth/logout", { method: "POST", csrfToken, skipAuthHandler: true });
  },
};

/** 健康检查（公共）。 */
export const healthApi = {
  get(): Promise<HealthResponse> {
    return apiFetch<HealthResponse>("/api/health", { method: "GET", skipAuthHandler: true });
  },
};

/** 实例管理：`/api/instances`。写操作均需 CSRF。 */
export const instancesApi = {
  list(): Promise<InstanceListResponse> {
    return apiFetch<InstanceListResponse>("/api/instances", { method: "GET" });
  },

  get(id: string): Promise<Instance> {
    return apiFetch<Instance>(instancePath(id), { method: "GET" });
  },

  create(body: InstanceCreate, csrfToken: string | null): Promise<Instance> {
    return apiFetch<Instance>("/api/instances", { method: "POST", body, csrfToken });
  },

  update(id: string, body: InstancePatch, csrfToken: string | null): Promise<Instance> {
    return apiFetch<Instance>(instancePath(id), { method: "PATCH", body, csrfToken });
  },

  /** 删除实例（仅 stopped 可删；成功为 204 无体）。 */
  remove(id: string, csrfToken: string | null): Promise<void> {
    return apiFetch<void>(instancePath(id), { method: "DELETE", csrfToken });
  },

  start(id: string, csrfToken: string | null): Promise<Instance> {
    return apiFetch<Instance>(instancePath(id, "/start"), { method: "POST", csrfToken });
  },

  stop(id: string, csrfToken: string | null): Promise<Instance> {
    return apiFetch<Instance>(instancePath(id, "/stop"), { method: "POST", csrfToken });
  },

  /** 轮换隧道令牌（运行中/已停止均可；旧隧道被服务端断开）。 */
  rotateToken(id: string, csrfToken: string | null): Promise<Instance> {
    return apiFetch<Instance>(instancePath(id, "/token/rotate"), { method: "POST", csrfToken });
  },
};

/** 服务端配置：`/api/config`。 */
export const configApi = {
  get(): Promise<ConfigView> {
    return apiFetch<ConfigView>("/api/config", { method: "GET" });
  },

  /** 提交变更字段（PATCH 需 CSRF）；成功返回与 GET 同构的视图。 */
  update(patch: ServerConfigPatch, csrfToken: string | null): Promise<ConfigView> {
    return apiFetch<ConfigView>("/api/config", { method: "PATCH", body: patch, csrfToken });
  },
};

/** 封禁记录：`GET /api/bans`（只读）。 */
export const bansApi = {
  list(): Promise<BansResponse> {
    return apiFetch<BansResponse>("/api/bans", { method: "GET" });
  },
};

/** 指标：快照与历史。 */
export const metricsApi = {
  /** 快照；省略 `instanceId` 返回全局，带实例 id 仅统计该实例。 */
  snapshot(instanceId?: string): Promise<MetricsSnapshot> {
    return apiFetch<MetricsSnapshot>(`/api/metrics/snapshot${buildQueryString({ instanceId })}`, { method: "GET" });
  },

  /** 历史趋势；`metric` 必填，`range` 缺省 1h。 */
  history(query: MetricsHistoryQuery): Promise<MetricsHistoryResponse> {
    return apiFetch<MetricsHistoryResponse>(`/api/metrics/history${buildQueryString({ ...query })}`, { method: "GET" });
  },
};

/** 日志：`GET /api/logs`（cursor 分页，最新在上）。 */
export const logsApi = {
  list(query: LogsQuery = {}): Promise<LogsResponse> {
    return apiFetch<LogsResponse>(`/api/logs${buildQueryString({ ...query })}`, { method: "GET" });
  },
};

/** 审计：`GET /api/audit`（cursor 分页，最新在上，只读）。 */
export const auditApi = {
  list(query: AuditQuery = {}): Promise<AuditResponse> {
    return apiFetch<AuditResponse>(`/api/audit${buildQueryString({ ...query })}`, { method: "GET" });
  },
};