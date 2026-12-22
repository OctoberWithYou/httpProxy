/**
 * 实例表单的纯数据模型：字段元数据、默认值、前端校验与请求体构造。
 *
 * 校验规则与 `docs/config.md` §4.2、`api-contract.md` §4.4 对齐（服务端仍为最终权威：
 * 这里只做必填 / 类型 / 范围 / 明显格式的前端拦截，CIDR 等复杂规则由服务端 422 details 回传）。
 */

import type { Instance, InstanceConfigFields, InstanceCreate, InstancePatch, TargetScheme } from "@/lib/types";

/** 实例 16 个可配置字段的键。 */
export type InstanceFormField = keyof InstanceConfigFields;

export type InstanceFormMode = "create" | "edit";

/**
 * 表单状态：所有输入都以字符串保存（数字输入保留用户原始文本，便于显示字段级校验错误），
 * `targetScheme` 为枚举，`targetTlsInsecure` 为布尔，`ipWhitelist`/`tunnelIpWhitelist` 为多行/逗号分隔的原始文本。
 */
export type InstanceFormValues = {
  [K in keyof InstanceConfigFields]: K extends "targetTlsInsecure"
    ? boolean
    : K extends "targetScheme"
      ? TargetScheme
      : string;
};

/** 字段级错误（键为规范字段名）。 */
export type InstanceFormErrors = Partial<Record<InstanceFormField, string>>;

/** 实例表单中的 9 个整数输入字段。 */
export type NumericFormField =
  | "proxyPort"
  | "tunnelPort"
  | "targetPort"
  | "compressionLevel"
  | "maxRequestBodyBytes"
  | "maxConcurrentRequests"
  | "heartbeatIntervalSeconds"
  | "targetConnectTimeoutMs"
  | "targetResponseHeaderTimeoutMs";

interface NumericFieldRule {
  label: string;
  min: number;
  max: number;
}

/** 数值字段的合法闭区间与中文名称（与 config.md §4.2 一致）。 */
export const INSTANCE_NUMERIC_FIELD_RULES: Record<NumericFormField, NumericFieldRule> = {
  proxyPort: { label: "代理端口", min: 1, max: 65535 },
  tunnelPort: { label: "隧道端口", min: 1, max: 65535 },
  targetPort: { label: "目标端口", min: 1, max: 65535 },
  compressionLevel: { label: "压缩级别", min: 1, max: 22 },
  maxRequestBodyBytes: { label: "请求体上限", min: 1024, max: 1073741824 },
  maxConcurrentRequests: { label: "最大并发请求数", min: 1, max: 65536 },
  heartbeatIntervalSeconds: { label: "心跳间隔", min: 1, max: 3600 },
  targetConnectTimeoutMs: { label: "目标连接超时", min: 100, max: 600000 },
  targetResponseHeaderTimeoutMs: { label: "目标响应头超时", min: 100, max: 3600000 },
};

const NUMERIC_FORM_FIELDS: readonly NumericFormField[] = [
  "proxyPort",
  "tunnelPort",
  "targetPort",
  "compressionLevel",
  "maxRequestBodyBytes",
  "maxConcurrentRequests",
  "heartbeatIntervalSeconds",
  "targetConnectTimeoutMs",
  "targetResponseHeaderTimeoutMs",
];

/** 实例 16 个可配置字段的中文标签（与 `config.md` §4.2 字段一一对应）。 */
export const INSTANCE_FORM_FIELD_LABELS: Record<InstanceFormField, string> = {
  name: "实例名称",
  proxyPort: "代理端口",
  tunnelPort: "隧道端口",
  targetScheme: "目标协议",
  targetHost: "目标主机",
  targetPort: "目标端口",
  ipWhitelist: "IP 白名单（代理入口）",
  tunnelIpWhitelist: "隧道客户端 IP 白名单",
  compressionLevel: "压缩级别",
  tunnelToken: "隧道令牌",
  maxRequestBodyBytes: "请求体上限（字节）",
  maxConcurrentRequests: "最大并发请求数",
  heartbeatIntervalSeconds: "心跳间隔（秒）",
  targetConnectTimeoutMs: "目标连接超时（毫秒）",
  targetResponseHeaderTimeoutMs: "目标响应头超时（毫秒）",
  targetTlsInsecure: "跳过目标 TLS 证书校验",
};

/** 各字段的填写说明（范围 / 默认值 / 格式提示）。 */
export const INSTANCE_FORM_FIELD_HINTS: Record<InstanceFormField, string> = {
  name: "必填；去除首尾空白后 1–64 个字符，不能包含控制字符；名称不区分大小写且不可重复。",
  proxyPort: "必填；1–65535 的整数。代理入口监听端口，不能与管理端口或其他实例的端口冲突。",
  tunnelPort: "必填；1–65535 的整数，必须不同于代理端口。客户端通过该端口接入隧道。",
  targetScheme: "目标服务使用的协议：http 或 https（默认 http）。",
  targetHost: "必填；1–253 个字符的主机名、IPv4 或 IPv6 字面量（IPv6 不要加方括号），不能包含协议前缀、端口或路径。",
  targetPort: "必填；1–65535 的整数。目标服务监听的端口。",
  ipWhitelist: "每行一条 IP 或 CIDR，也可用逗号分隔；以 # 开头的行为注释；留空表示拒绝所有来源 IP（默认拒绝）。需要放行全部时填写 0.0.0.0/0（IPv4）和 ::/0（IPv6），或直接点击上方“允许所有 IP”。",
  tunnelIpWhitelist: "限制可连接隧道端口（tunnelPort）的客户端来源 IP；每行一条 IP 或 CIDR，也可用逗号分隔；# 开头为注释；留空表示拒绝所有隧道客户端（默认拒绝）。需要放行全部时填写 0.0.0.0/0（IPv4）和 ::/0（IPv6），或直接点击上方“允许所有 IP”。",
  compressionLevel: "1–22 的整数，默认 12。1–12 → 512KB 窗口，13–15 → 1MB，16–18 → 2MB，19–22 → 4MB。注意：高等级（尤其 19–22）编码器内存占用很高（单连接可达数百 MB），内存较小的服务器请使用 3–12。",
  tunnelToken: "16–128 位，仅允许字母、数字、下划线和连字符。",
  maxRequestBodyBytes: "1024–1073741824 的整数（字节），默认 67108864（64 MiB）。",
  maxConcurrentRequests: "1–65536 的整数，默认 1024。",
  heartbeatIntervalSeconds: "1–3600 的整数（秒），默认 30。",
  targetConnectTimeoutMs: "100–600000 的整数（毫秒），默认 10000。",
  targetResponseHeaderTimeoutMs: "100–3600000 的整数（毫秒），默认 60000。",
  targetTlsInsecure: "默认关闭。开启后跳过目标 HTTPS 证书链与主机名校验，仅用于自签或测试目标（存在中间人风险）。",
};

/** 创建实例时的初始表单值：有默认值的字段预填服务端默认值，tunnelToken 留空表示自动生成。 */
export function createDefaultFormValues(): InstanceFormValues {
  return {
    name: "",
    proxyPort: "",
    tunnelPort: "",
    targetScheme: "http",
    targetHost: "",
    targetPort: "",
    ipWhitelist: "",
    tunnelIpWhitelist: "",
    compressionLevel: "12",
    tunnelToken: "",
    maxRequestBodyBytes: "67108864",
    maxConcurrentRequests: "1024",
    heartbeatIntervalSeconds: "30",
    targetConnectTimeoutMs: "10000",
    targetResponseHeaderTimeoutMs: "60000",
    targetTlsInsecure: false,
  };
}

/** 把已有实例转换为编辑表单初值（所有 16 个可配置字段均回填）。 */
export function instanceToFormValues(instance: Instance): InstanceFormValues {
  return {
    name: instance.name,
    proxyPort: String(instance.proxyPort),
    tunnelPort: String(instance.tunnelPort),
    targetScheme: instance.targetScheme,
    targetHost: instance.targetHost,
    targetPort: String(instance.targetPort),
    ipWhitelist: instance.ipWhitelist.join("\n"),
    tunnelIpWhitelist: instance.tunnelIpWhitelist.join("\n"),
    compressionLevel: String(instance.compressionLevel),
    tunnelToken: instance.tunnelToken,
    maxRequestBodyBytes: String(instance.maxRequestBodyBytes),
    maxConcurrentRequests: String(instance.maxConcurrentRequests),
    heartbeatIntervalSeconds: String(instance.heartbeatIntervalSeconds),
    targetConnectTimeoutMs: String(instance.targetConnectTimeoutMs),
    targetResponseHeaderTimeoutMs: String(instance.targetResponseHeaderTimeoutMs),
    targetTlsInsecure: instance.targetTlsInsecure,
  };
}

/** 结构字段：仅当实例为 stopped 时可修改（运行中热字段之外的字段）。 */
export function isStructuralField(field: InstanceFormField): boolean {
  return (
    field === "proxyPort" ||
    field === "tunnelPort" ||
    field === "targetScheme" ||
    field === "targetHost" ||
    field === "targetPort"
  );
}

const FORM_FIELD_SET: ReadonlySet<string> = new Set<string>(Object.keys(INSTANCE_FORM_FIELD_LABELS));

/** 判断服务端 `details[].field` 是否对应表单字段。 */
export function isInstanceFormField(field: string): field is InstanceFormField {
  return FORM_FIELD_SET.has(field);
}

/** 把多行 / 逗号分隔的白名单文本规范化为数组：trim、丢弃空项与 `#` 注释项、保留顺序。 */
export function splitIpWhitelist(raw: string): string[] {
  return raw
    .split(/[\n,，]+/)
    .map((item) => item.trim())
    .filter((item) => item.length > 0 && !item.startsWith("#"));
}

type IntegerParseResult = { ok: true; value: number } | { ok: false; error: string };

function parseIntegerField(raw: string, field: NumericFormField): IntegerParseResult {
  const rule = INSTANCE_NUMERIC_FIELD_RULES[field];
  const text = raw.trim();
  if (text.length === 0) return { ok: false, error: `请输入${rule.label}` };
  if (!/^\d+$/.test(text)) return { ok: false, error: `${rule.label}必须是整数` };
  const value = Number(text);
  if (!Number.isSafeInteger(value)) return { ok: false, error: `${rule.label}数值过大` };
  if (value < rule.min || value > rule.max) {
    return { ok: false, error: `${rule.label}必须在 ${rule.min}–${rule.max} 之间` };
  }
  return { ok: true, value };
}

/**
 * 校验目标主机（config.md §4.2）：1–253 字符；主机名 / IPv4 / 不带方括号的 IPv6 字面量；
 * 不含空白、`/`、`?`、`#`、`@`、`://` 或端口。复杂主机名合法性由服务端最终判定。
 */
export function validateTargetHost(raw: string): string | null {
  const host = raw.trim();
  if (host.length === 0) return "请输入目标主机";
  if (host.length > 253) return "目标主机长度不能超过 253 个字符";
  if (/\s/.test(host)) return "目标主机不能包含空白字符";
  if (host.includes("://")) return "目标主机不能包含协议前缀（如 http://）";
  if (/[/?#@]/.test(host)) return "目标主机不能包含 /、?、#、@ 字符";
  if (host.startsWith("[") || host.endsWith("]")) return "IPv6 字面量请不要加方括号，例如直接填写 ::1";
  if (host.includes(":")) {
    const colonCount = (host.match(/:/g) ?? []).length;
    const looksLikeIpv6 = colonCount >= 2 && /^[0-9a-fA-F:.]+$/.test(host);
    if (!looksLikeIpv6) return "目标主机格式无效：不能包含端口；IPv6 字面量请填写完整地址（如 ::1）";
  }
  return null;
}

function validateTunnelToken(raw: string): string | null {
  const token = raw.trim();
  if (token.length === 0) return null; // 创建：留空由服务端自动生成；编辑：留空表示不修改
  if (token.length < 16 || token.length > 128) return "令牌长度需为 16–128 个字符";
  if (!/^[A-Za-z0-9_-]+$/.test(token)) return "令牌只能包含字母、数字、下划线和连字符";
  return null;
}

/** 通过校验后的强类型字段值（tunnelToken 为空字符串表示创建时自动生成 / 编辑时不修改）。 */
export interface ValidatedInstanceForm {
  name: string;
  proxyPort: number;
  tunnelPort: number;
  targetScheme: TargetScheme;
  targetHost: string;
  targetPort: number;
  ipWhitelist: string[];
  tunnelIpWhitelist: string[];
  compressionLevel: number;
  tunnelToken: string;
  maxRequestBodyBytes: number;
  maxConcurrentRequests: number;
  heartbeatIntervalSeconds: number;
  targetConnectTimeoutMs: number;
  targetResponseHeaderTimeoutMs: number;
  targetTlsInsecure: boolean;
}

export interface InstanceFormValidationResult {
  errors: InstanceFormErrors;
  /** 仅当 `errors` 为空时非 null。 */
  parsed: ValidatedInstanceForm | null;
}

/**
 * 校验整张实例表单。返回字段级错误与（无错误时的）强类型解析结果；不会修改入参、不会抛异常。
 */
export function validateInstanceForm(values: InstanceFormValues): InstanceFormValidationResult {
  const errors: InstanceFormErrors = {};

  const trimmedName = values.name.trim();
  if (trimmedName.length === 0) errors.name = "请输入实例名称";
  else if (Array.from(trimmedName).length > 64) errors.name = "实例名称长度不能超过 64 个字符";
  else if (/[\u0000-\u001f\u007f]/.test(trimmedName)) errors.name = "实例名称不能包含控制字符";

  const hostError = validateTargetHost(values.targetHost);
  if (hostError) errors.targetHost = hostError;

  const tokenError = validateTunnelToken(values.tunnelToken);
  if (tokenError) errors.tunnelToken = tokenError;

  const numericResults = {
    proxyPort: parseIntegerField(values.proxyPort, "proxyPort"),
    tunnelPort: parseIntegerField(values.tunnelPort, "tunnelPort"),
    targetPort: parseIntegerField(values.targetPort, "targetPort"),
    compressionLevel: parseIntegerField(values.compressionLevel, "compressionLevel"),
    maxRequestBodyBytes: parseIntegerField(values.maxRequestBodyBytes, "maxRequestBodyBytes"),
    maxConcurrentRequests: parseIntegerField(values.maxConcurrentRequests, "maxConcurrentRequests"),
    heartbeatIntervalSeconds: parseIntegerField(values.heartbeatIntervalSeconds, "heartbeatIntervalSeconds"),
    targetConnectTimeoutMs: parseIntegerField(values.targetConnectTimeoutMs, "targetConnectTimeoutMs"),
    targetResponseHeaderTimeoutMs: parseIntegerField(values.targetResponseHeaderTimeoutMs, "targetResponseHeaderTimeoutMs"),
  };
  for (const field of NUMERIC_FORM_FIELDS) {
    const result = numericResults[field];
    if (!result.ok) errors[field] = result.error;
  }

  const {
    proxyPort,
    tunnelPort,
    targetPort,
    compressionLevel,
    maxRequestBodyBytes,
    maxConcurrentRequests,
    heartbeatIntervalSeconds,
    targetConnectTimeoutMs,
    targetResponseHeaderTimeoutMs,
  } = numericResults;
  if (proxyPort.ok && tunnelPort.ok && proxyPort.value === tunnelPort.value) {
    errors.tunnelPort = "隧道端口不能与代理端口相同";
  }

  if (
    Object.keys(errors).length > 0 ||
    !proxyPort.ok ||
    !tunnelPort.ok ||
    !targetPort.ok ||
    !compressionLevel.ok ||
    !maxRequestBodyBytes.ok ||
    !maxConcurrentRequests.ok ||
    !heartbeatIntervalSeconds.ok ||
    !targetConnectTimeoutMs.ok ||
    !targetResponseHeaderTimeoutMs.ok
  ) {
    return { errors, parsed: null };
  }

  return {
    errors: {},
    parsed: {
      name: trimmedName,
      proxyPort: proxyPort.value,
      tunnelPort: tunnelPort.value,
      targetScheme: values.targetScheme,
      targetHost: values.targetHost.trim(),
      targetPort: targetPort.value,
      ipWhitelist: splitIpWhitelist(values.ipWhitelist),
      tunnelIpWhitelist: splitIpWhitelist(values.tunnelIpWhitelist),
      compressionLevel: compressionLevel.value,
      tunnelToken: values.tunnelToken.trim(),
      maxRequestBodyBytes: maxRequestBodyBytes.value,
      maxConcurrentRequests: maxConcurrentRequests.value,
      heartbeatIntervalSeconds: heartbeatIntervalSeconds.value,
      targetConnectTimeoutMs: targetConnectTimeoutMs.value,
      targetResponseHeaderTimeoutMs: targetResponseHeaderTimeoutMs.value,
      targetTlsInsecure: values.targetTlsInsecure,
    },
  };
}

/** 构造 `POST /api/instances` 请求体：tunnelToken 为空时省略（服务端自动生成）。 */
export function toInstanceCreate(parsed: ValidatedInstanceForm): InstanceCreate {
  const payload: InstanceCreate = {
    name: parsed.name,
    proxyPort: parsed.proxyPort,
    tunnelPort: parsed.tunnelPort,
    targetScheme: parsed.targetScheme,
    targetHost: parsed.targetHost,
    targetPort: parsed.targetPort,
    ipWhitelist: parsed.ipWhitelist,
    tunnelIpWhitelist: parsed.tunnelIpWhitelist,
    compressionLevel: parsed.compressionLevel,
    maxRequestBodyBytes: parsed.maxRequestBodyBytes,
    maxConcurrentRequests: parsed.maxConcurrentRequests,
    heartbeatIntervalSeconds: parsed.heartbeatIntervalSeconds,
    targetConnectTimeoutMs: parsed.targetConnectTimeoutMs,
    targetResponseHeaderTimeoutMs: parsed.targetResponseHeaderTimeoutMs,
    targetTlsInsecure: parsed.targetTlsInsecure,
  };
  if (parsed.tunnelToken !== "") payload.tunnelToken = parsed.tunnelToken;
  return payload;
}

/**
 * 构造 `PATCH /api/instances/{id}`：只包含相对打开表单时的实例快照发生变化的字段。
 * 令牌为空或与原值相同视为不修改（不提交 tunnelToken），避免误轮换。
 */
export function toInstancePatch(parsed: ValidatedInstanceForm, initial: Instance): InstancePatch {
  const patch: InstancePatch = {};
  if (parsed.name !== initial.name) patch.name = parsed.name;
  if (parsed.proxyPort !== initial.proxyPort) patch.proxyPort = parsed.proxyPort;
  if (parsed.tunnelPort !== initial.tunnelPort) patch.tunnelPort = parsed.tunnelPort;
  if (parsed.targetScheme !== initial.targetScheme) patch.targetScheme = parsed.targetScheme;
  if (parsed.targetHost !== initial.targetHost) patch.targetHost = parsed.targetHost;
  if (parsed.targetPort !== initial.targetPort) patch.targetPort = parsed.targetPort;
  const whitelistChanged =
    parsed.ipWhitelist.length !== initial.ipWhitelist.length ||
    parsed.ipWhitelist.some((item, index) => item !== initial.ipWhitelist[index]);
  if (whitelistChanged) patch.ipWhitelist = parsed.ipWhitelist;
  const tunnelWhitelistChanged =
    parsed.tunnelIpWhitelist.length !== initial.tunnelIpWhitelist.length ||
    parsed.tunnelIpWhitelist.some((item, index) => item !== initial.tunnelIpWhitelist[index]);
  if (tunnelWhitelistChanged) patch.tunnelIpWhitelist = parsed.tunnelIpWhitelist;
  if (parsed.compressionLevel !== initial.compressionLevel) patch.compressionLevel = parsed.compressionLevel;
  if (parsed.tunnelToken !== "" && parsed.tunnelToken !== initial.tunnelToken) patch.tunnelToken = parsed.tunnelToken;
  if (parsed.maxRequestBodyBytes !== initial.maxRequestBodyBytes) patch.maxRequestBodyBytes = parsed.maxRequestBodyBytes;
  if (parsed.maxConcurrentRequests !== initial.maxConcurrentRequests) patch.maxConcurrentRequests = parsed.maxConcurrentRequests;
  if (parsed.heartbeatIntervalSeconds !== initial.heartbeatIntervalSeconds) {
    patch.heartbeatIntervalSeconds = parsed.heartbeatIntervalSeconds;
  }
  if (parsed.targetConnectTimeoutMs !== initial.targetConnectTimeoutMs) {
    patch.targetConnectTimeoutMs = parsed.targetConnectTimeoutMs;
  }
  if (parsed.targetResponseHeaderTimeoutMs !== initial.targetResponseHeaderTimeoutMs) {
    patch.targetResponseHeaderTimeoutMs = parsed.targetResponseHeaderTimeoutMs;
  }
  if (parsed.targetTlsInsecure !== initial.targetTlsInsecure) patch.targetTlsInsecure = parsed.targetTlsInsecure;
  return patch;
}
