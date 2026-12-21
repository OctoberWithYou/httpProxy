/**
 * 配置页的纯数据模型：字段元数据（中文标签/说明/范围/单位/默认值）、四分区划分、
 * 表单状态转换、前端校验与「仅变更字段」PATCH 构造。
 *
 * 规则来源：`docs/config.md` §3.2 与 `api-contract.md` §4.5；服务端仍为最终权威
 * （TLS 文件 PEM/配对校验、adminPort 与实例端口冲突等由服务端 409/422 返回并映射到字段）。
 */

import type {
  ConfigView,
  LogLevel,
  ServerConfigField,
  ServerConfigPatch,
  ServerConfigReadOnly,
  ServerConfigReadOnlyField,
  ServerConfigRestartField,
  ServerConfigValues,
} from "@/lib/types";
import { SERVER_CONFIG_RESTART_FIELDS, SERVER_CONFIG_WRITABLE_FIELDS } from "@/lib/types";

export type ConfigFieldKind = "text" | "integer" | "boolean" | "enum" | "tlsPath";

export interface ConfigFieldMeta {
  key: ServerConfigField;
  /** 中文标签（与 config.md §3.2 字段一一对应）。 */
  label: string;
  kind: ConfigFieldKind;
  /** 说明（用途/影响）。 */
  description: string;
  /** 取值范围或格式规则（中文）。 */
  ruleText: string;
  /** 单位（如 秒 / 天 / 端口）；无单位为空。 */
  unit?: string;
  /** 默认值的展示文本。 */
  defaultText: string;
  /** 是否在表单中占满整行（路径类等长文本）。 */
  wide?: boolean;
}

export interface ConfigSectionMeta {
  id: "admin" | "session" | "logging" | "metrics";
  title: string;
  description: string;
  fields: readonly ServerConfigField[];
}

export type IntegerConfigField =
  | "adminPort"
  | "sessionTtlSeconds"
  | "logRetentionDays"
  | "auditRetentionDays"
  | "metricsIntervalSeconds"
  | "metricsRetentionDays"
  | "metricsMaxIps"
  | "metricsMaxPaths"
  | "metricsStoreTopIps"
  | "metricsStoreTopPaths";

interface IntegerRule {
  min: number;
  max: number;
}

/** 整数配置项的合法闭区间（与 config.md §3.2 一致）。 */
export const CONFIG_INTEGER_RULES: Record<IntegerConfigField, IntegerRule> = {
  adminPort: { min: 1, max: 65535 },
  sessionTtlSeconds: { min: 10, max: 604800 },
  logRetentionDays: { min: 1, max: 365 },
  auditRetentionDays: { min: 1, max: 3650 },
  metricsIntervalSeconds: { min: 1, max: 3600 },
  metricsRetentionDays: { min: 1, max: 365 },
  metricsMaxIps: { min: 1, max: 1000000 },
  metricsMaxPaths: { min: 1, max: 1000000 },
  metricsStoreTopIps: { min: 1, max: 10000 },
  metricsStoreTopPaths: { min: 1, max: 10000 },
};

const INTEGER_FIELDS: readonly IntegerConfigField[] = [
  "adminPort",
  "sessionTtlSeconds",
  "logRetentionDays",
  "auditRetentionDays",
  "metricsIntervalSeconds",
  "metricsRetentionDays",
  "metricsMaxIps",
  "metricsMaxPaths",
  "metricsStoreTopIps",
  "metricsStoreTopPaths",
];

/** 15 个可写字段的元数据（顺序与四分区渲染顺序一致）。 */
export const CONFIG_FIELD_META: Record<ServerConfigField, ConfigFieldMeta> = {
  adminBind: {
    key: "adminBind",
    label: "管理入口监听地址",
    kind: "text",
    description: "管理台 HTTPS 监听的绑定地址；修改后需重启服务端生效。",
    ruleText: "合法 IPv4/IPv6 字面量，或 0.0.0.0 / ::；不能包含端口、空白或主机名",
    defaultText: "0.0.0.0",
  },
  adminPort: {
    key: "adminPort",
    label: "管理入口端口",
    kind: "integer",
    description: "管理台 HTTPS 监听端口；修改后需重启服务端生效。不得与任何实例的代理/隧道端口冲突。",
    ruleText: "1–65535 的整数",
    unit: "端口",
    defaultText: "9443",
  },
  tlsCertFile: {
    key: "tlsCertFile",
    label: "TLS 证书文件",
    kind: "tlsPath",
    description: "HTTPS 证书 PEM 文件路径（相对 dataDir 或绝对路径）；留空为 null（自动自签证书）。必须与私钥文件同时填写或同时留空。",
    ruleText: "null 或非空字符串，≤1024 字符；保存时服务端校验文件存在、可读、合法 PEM 且与私钥匹配",
    unit: "路径",
    defaultText: "null（自动自签）",
    wide: true,
  },
  tlsKeyFile: {
    key: "tlsKeyFile",
    label: "TLS 私钥文件",
    kind: "tlsPath",
    description: "HTTPS 私钥 PEM 文件路径（相对 dataDir 或绝对路径）；留空为 null（自动自签证书）。必须与证书文件成对配置。",
    ruleText: "null 或非空字符串，≤1024 字符；保存时服务端校验与证书配对",
    unit: "路径",
    defaultText: "null（自动自签）",
    wide: true,
  },
  sessionTtlSeconds: {
    key: "sessionTtlSeconds",
    label: "会话有效期",
    kind: "integer",
    description: "管理员登录会话的有效期；修改后仅对新签发的会话生效，既有会话保持原到期时间。",
    ruleText: "10–604800 的整数",
    unit: "秒",
    defaultText: "43200（12 小时）",
  },
  logLevel: {
    key: "logLevel",
    label: "日志级别",
    kind: "enum",
    description: "运行日志最低输出级别（trace < debug < info < warn < error）；热生效，保存后新日志立即按新级别过滤。",
    ruleText: "trace / debug / info / warn / error（小写精确）",
    defaultText: "info",
  },
  logRetentionDays: {
    key: "logRetentionDays",
    label: "日志保留天数",
    kind: "integer",
    description: "运行日志文件的保留天数；热生效，后续清理轮次按新值执行。",
    ruleText: "1–365 的整数",
    unit: "天",
    defaultText: "7",
  },
  auditRetentionDays: {
    key: "auditRetentionDays",
    label: "审计保留天数",
    kind: "integer",
    description: "审计事件记录的保留天数；热生效，后续清理轮次按新值执行。",
    ruleText: "1–3650 的整数",
    unit: "天",
    defaultText: "90",
  },
  metricsEnabled: {
    key: "metricsEnabled",
    label: "启用指标采集",
    kind: "boolean",
    description: "是否启用指标采集、快照汇总与历史落库；热生效（≤2s）。关闭后指标接口仅返回 enabled=false 与 ts，恢复启用后累计计数不归零。",
    ruleText: "true / false",
    defaultText: "true",
  },
  metricsIntervalSeconds: {
    key: "metricsIntervalSeconds",
    label: "指标汇总周期",
    kind: "integer",
    description: "指标汇总与历史采样的周期；热生效（≤2s），下一个周期起按新间隔执行。",
    ruleText: "1–3600 的整数",
    unit: "秒",
    defaultText: "10",
  },
  metricsRetentionDays: {
    key: "metricsRetentionDays",
    label: "指标保留天数",
    kind: "integer",
    description: "指标历史样本的保留天数；热生效，下一轮清理按新值执行。",
    ruleText: "1–365 的整数",
    unit: "天",
    defaultText: "7",
  },
  metricsMaxIps: {
    key: "metricsMaxIps",
    label: "指标 IP 基数上限",
    kind: "integer",
    description: "单个汇总周期内 IP 维度的最大不同键数量，超出部分计入 __overflow__；热生效（下个周期）。",
    ruleText: "1–1000000 的整数",
    unit: "个",
    defaultText: "10000",
  },
  metricsMaxPaths: {
    key: "metricsMaxPaths",
    label: "指标路径基数上限",
    kind: "integer",
    description: "单个汇总周期内路径维度的最大不同键数量，超出部分计入 __overflow__；热生效（下个周期）。",
    ruleText: "1–1000000 的整数",
    unit: "个",
    defaultText: "1000",
  },
  metricsStoreTopIps: {
    key: "metricsStoreTopIps",
    label: "存储 IP TOP 数量",
    kind: "integer",
    description: "写入指标存储并在快照 ips[] 中返回的 IP TOP 行数上限；热生效（下个周期）。",
    ruleText: "1–10000 的整数",
    unit: "行",
    defaultText: "100",
  },
  metricsStoreTopPaths: {
    key: "metricsStoreTopPaths",
    label: "存储路径 TOP 数量",
    kind: "integer",
    description: "写入指标存储并在快照 paths[] 中返回的路径 TOP 行数上限；热生效（下个周期）。",
    ruleText: "1–10000 的整数",
    unit: "行",
    defaultText: "100",
  },
};

/** 配置页四分区（全部 15 个可写字段，每项恰好出现一次）。 */
export const CONFIG_SECTIONS: readonly ConfigSectionMeta[] = [
  {
    id: "admin",
    title: "管理入口与 TLS",
    description: "管理台监听地址、端口与 HTTPS 证书配置；均为重启生效项。",
    fields: ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"],
  },
  {
    id: "session",
    title: "会话",
    description: "管理员会话有效期；仅对新签发的会话生效。",
    fields: ["sessionTtlSeconds"],
  },
  {
    id: "logging",
    title: "日志与审计",
    description: "运行日志级别与日志 / 审计记录的保留天数；均热生效。",
    fields: ["logLevel", "logRetentionDays", "auditRetentionDays"],
  },
  {
    id: "metrics",
    title: "指标",
    description: "指标采集开关、汇总周期、保留天数、基数上限与存储 TOP 行数；均热生效。",
    fields: [
      "metricsEnabled",
      "metricsIntervalSeconds",
      "metricsRetentionDays",
      "metricsMaxIps",
      "metricsMaxPaths",
      "metricsStoreTopIps",
      "metricsStoreTopPaths",
    ],
  },
];

export interface ConfigReadOnlyMeta {
  key: ServerConfigReadOnlyField;
  label: string;
  description: string;
}

/** 4 个只读项（只读展示，不提供输入控件）。 */
export const CONFIG_READONLY_META: readonly ConfigReadOnlyMeta[] = [
  { key: "dataDir", label: "数据目录", description: "运行时数据根目录（server.json、instances.json、bans.json、日志与审计等）。" },
  { key: "staticDir", label: "静态资源目录", description: "管理台静态导出产物目录（由服务端同源直接托管）。" },
  { key: "metricsDbPath", label: "指标数据库路径", description: "指标历史 SQLite 数据库路径（由数据目录固定派生）。" },
  { key: "version", label: "服务端版本", description: "当前运行的服务端构建版本。" },
];

/** 日志级别下拉选项（值 + 中文说明）。 */
export const LOG_LEVEL_OPTIONS: readonly { value: LogLevel; label: string }[] = [
  { value: "trace", label: "trace（追踪）" },
  { value: "debug", label: "debug（调试）" },
  { value: "info", label: "info（信息）" },
  { value: "warn", label: "warn（警告）" },
  { value: "error", label: "error（错误）" },
];

/** 配置表单状态：整数/文本以字符串保存（保留用户原始输入用于校验提示），布尔为 boolean，logLevel 为枚举。 */
export interface ConfigFormState {
  adminBind: string;
  adminPort: string;
  tlsCertFile: string;
  tlsKeyFile: string;
  sessionTtlSeconds: string;
  logLevel: LogLevel;
  logRetentionDays: string;
  auditRetentionDays: string;
  metricsEnabled: boolean;
  metricsIntervalSeconds: string;
  metricsRetentionDays: string;
  metricsMaxIps: string;
  metricsMaxPaths: string;
  metricsStoreTopIps: string;
  metricsStoreTopPaths: string;
}

export type ConfigFieldErrors = Partial<Record<ServerConfigField, string>>;

const SERVER_CONFIG_FIELD_SET: ReadonlySet<string> = new Set<string>(Object.keys(CONFIG_FIELD_META));

/** 判断服务端 `details[].field` 是否对应可写配置字段。 */
export function isServerConfigField(field: string): field is ServerConfigField {
  return SERVER_CONFIG_FIELD_SET.has(field);
}

/** 判断字段是否属于重启生效项（adminBind / adminPort / tlsCertFile / tlsKeyFile）。 */
export function isRestartField(field: ServerConfigField): field is ServerConfigRestartField {
  return (SERVER_CONFIG_RESTART_FIELDS as readonly string[]).includes(field);
}

/** 判断字段是否为整数类型（用于渲染 number 控件与 min/max 属性）。 */
export function isIntegerConfigField(field: ServerConfigField): field is IntegerConfigField {
  return field in CONFIG_INTEGER_RULES;
}

/** 从 `GET /api/config` 视图构造表单初值（tls 路径的 null 映射为空字符串）。 */
export function toFormState(values: ServerConfigValues): ConfigFormState {
  return {
    adminBind: values.adminBind,
    adminPort: String(values.adminPort),
    tlsCertFile: values.tlsCertFile ?? "",
    tlsKeyFile: values.tlsKeyFile ?? "",
    sessionTtlSeconds: String(values.sessionTtlSeconds),
    logLevel: values.logLevel,
    logRetentionDays: String(values.logRetentionDays),
    auditRetentionDays: String(values.auditRetentionDays),
    metricsEnabled: values.metricsEnabled,
    metricsIntervalSeconds: String(values.metricsIntervalSeconds),
    metricsRetentionDays: String(values.metricsRetentionDays),
    metricsMaxIps: String(values.metricsMaxIps),
    metricsMaxPaths: String(values.metricsMaxPaths),
    metricsStoreTopIps: String(values.metricsStoreTopIps),
    metricsStoreTopPaths: String(values.metricsStoreTopPaths),
  };
}

/** 统计表单相对服务端已保存值的未保存更改项数（字符串/布尔逐字段比较，含格式暂时非法的输入）。 */
export function countDirtyFields(form: ConfigFormState, initial: ServerConfigValues): number {
  const initialForm = toFormState(initial);
  let count = 0;
  for (const field of SERVER_CONFIG_WRITABLE_FIELDS) {
    if (form[field] !== initialForm[field]) count += 1;
  }
  return count;
}

/** 生效值 / 只读值的展示文本：数字原样（不加千分位，便于与 API 值核对）、null 标注自动自签、布尔附中文。 */
export function formatConfigDisplay(value: string | number | boolean | null | undefined): string {
  if (value === null || value === undefined) return "null（自动自签）";
  if (typeof value === "boolean") return value ? "true（启用）" : "false（关闭）";
  if (typeof value === "number") return String(value);
  return value === "" ? "（空）" : value;
}

/** 生效方式徽标文案。 */
export function applyModeLabel(view: ConfigView, field: ServerConfigField): "热生效" | "重启生效" {
  return view.applyMode[field] === "hot" ? "热生效" : "重启生效";
}

/** 当前生效值对应的展示文本（用于「当前生效值」行）。 */
export function effectiveDisplay(view: ConfigView, field: ServerConfigField): string {
  return formatConfigDisplay(view.effective[field]);
}

/** 只读项展示值。 */
export function readOnlyDisplay(readOnly: ServerConfigReadOnly, field: ServerConfigReadOnlyField): string {
  return formatConfigDisplay(readOnly[field]);
}

/**
 * 前端校验 adminBind：空/空白、IPv4 字面量（0–255）、IPv6 字面量（十六进制与冒号、至少两个冒号），
 * 或通配 0.0.0.0 / ::；不接受主机名、端口、斜杠或空白。
 */
export function validateAdminBind(raw: string): string | null {
  const value = raw.trim();
  if (value.length === 0) return "请输入管理入口监听地址";
  if (/\s/.test(value)) return "监听地址不能包含空白字符";
  if (value === "::" || value === "0.0.0.0") return null;
  if (value.includes(":")) {
    const colonCount = (value.match(/:/g) ?? []).length;
    if (colonCount >= 2 && /^[0-9a-fA-F:]+$/.test(value)) return null;
    return "监听地址必须是合法的 IPv4/IPv6 字面量（如 0.0.0.0、::、127.0.0.1、::1），不能包含端口或主机名";
  }
  const parts = value.split(".");
  if (parts.length === 4 && parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255)) return null;
  return "监听地址必须是合法的 IPv4/IPv6 字面量（如 0.0.0.0、::、127.0.0.1、::1），不能包含主机名或端口";
}

type IntegerParseResult = { ok: true; value: number } | { ok: false; error: string };

function parseInteger(raw: string, field: IntegerConfigField, label: string): IntegerParseResult {
  const text = raw.trim();
  if (text.length === 0) return { ok: false, error: `请输入${label}` };
  if (!/^\d+$/.test(text)) return { ok: false, error: `${label}必须是整数` };
  const parsed = Number(text);
  if (!Number.isSafeInteger(parsed)) return { ok: false, error: `${label}数值过大` };
  const rule = CONFIG_INTEGER_RULES[field];
  if (parsed < rule.min || parsed > rule.max) {
    return { ok: false, error: `${label}必须在 ${rule.min}–${rule.max} 之间` };
  }
  return { ok: true, value: parsed };
}

export interface ConfigPatchBuildResult {
  errors: ConfigFieldErrors;
  /** 仅包含相对初值发生变化的字段（无错误时可直接作为 PATCH 请求体）。 */
  patch: ServerConfigPatch;
  /** 实际发生变化的字段数。 */
  changedCount: number;
}

/**
 * 校验整张配置表单并构造「仅变更字段」的 PATCH：
 * - 整数严格匹配 `/^\d+$/` 并检查范围；adminBind 校验 IPv4/IPv6 字面量；
 * - tlsCertFile / tlsKeyFile 空字符串规范化为 null，并校验成对规则与 ≤1024 字符；
 * - 与初值相同的字段不进入 patch（全量无变化时 patch 为 {}）；但 TLS 例外：服务端要求同一 PATCH 中
 *   tlsCertFile 与 tlsKeyFile 必须成对出现，因此只要最终 TLS 成对、校验无错且任一 TLS 字段相对初值变化，
 *   就把两个字段一起写入（未变化的一方显式携带原值，清空时显式写 null）；两者均未变则不写 TLS 字段。
 */
export function validateAndBuildConfigPatch(
  form: ConfigFormState,
  initial: ServerConfigValues,
): ConfigPatchBuildResult {
  const errors: ConfigFieldErrors = {};
  const patch: ServerConfigPatch = {};
  let changedCount = 0;

  // 文本：管理入口监听地址
  const adminBind = form.adminBind.trim();
  const bindError = validateAdminBind(adminBind);
  if (bindError) errors.adminBind = bindError;
  else if (adminBind !== initial.adminBind) {
    patch.adminBind = adminBind;
    changedCount += 1;
  }

  // TLS 路径：空 → null；成对规则基于最终状态
  const certRaw = form.tlsCertFile.trim();
  const keyRaw = form.tlsKeyFile.trim();
  const certValue: string | null = certRaw === "" ? null : certRaw;
  const keyValue: string | null = keyRaw === "" ? null : keyRaw;
  if (certRaw.length > 1024) errors.tlsCertFile = "TLS 证书文件路径不能超过 1024 个字符";
  if (keyRaw.length > 1024) errors.tlsKeyFile = "TLS 私钥文件路径不能超过 1024 个字符";
  if ((certValue === null) !== (keyValue === null)) {
    if (certValue === null) errors.tlsCertFile = "证书文件与私钥文件必须同时填写或同时留空（自动自签）";
    else errors.tlsKeyFile = "证书文件与私钥文件必须同时填写或同时留空（自动自签）";
  }
  // 服务端校验要求同一 PATCH 中 tlsCertFile 与 tlsKeyFile 同时出现（成对 null 或成对非 null）：
  // 任一变化即成对写入两项（未变化的一方也显式携带当前规范化值）；成对/长度有错时两项都不写入。
  const tlsChanged = certValue !== initial.tlsCertFile || keyValue !== initial.tlsKeyFile;
  if (!errors.tlsCertFile && !errors.tlsKeyFile && tlsChanged) {
    patch.tlsCertFile = certValue;
    patch.tlsKeyFile = keyValue;
    if (certValue !== initial.tlsCertFile) changedCount += 1;
    if (keyValue !== initial.tlsKeyFile) changedCount += 1;
  }

  // 整数项
  const integerResults = {
    adminPort: parseInteger(form.adminPort, "adminPort", CONFIG_FIELD_META.adminPort.label),
    sessionTtlSeconds: parseInteger(form.sessionTtlSeconds, "sessionTtlSeconds", CONFIG_FIELD_META.sessionTtlSeconds.label),
    logRetentionDays: parseInteger(form.logRetentionDays, "logRetentionDays", CONFIG_FIELD_META.logRetentionDays.label),
    auditRetentionDays: parseInteger(form.auditRetentionDays, "auditRetentionDays", CONFIG_FIELD_META.auditRetentionDays.label),
    metricsIntervalSeconds: parseInteger(
      form.metricsIntervalSeconds,
      "metricsIntervalSeconds",
      CONFIG_FIELD_META.metricsIntervalSeconds.label,
    ),
    metricsRetentionDays: parseInteger(
      form.metricsRetentionDays,
      "metricsRetentionDays",
      CONFIG_FIELD_META.metricsRetentionDays.label,
    ),
    metricsMaxIps: parseInteger(form.metricsMaxIps, "metricsMaxIps", CONFIG_FIELD_META.metricsMaxIps.label),
    metricsMaxPaths: parseInteger(form.metricsMaxPaths, "metricsMaxPaths", CONFIG_FIELD_META.metricsMaxPaths.label),
    metricsStoreTopIps: parseInteger(form.metricsStoreTopIps, "metricsStoreTopIps", CONFIG_FIELD_META.metricsStoreTopIps.label),
    metricsStoreTopPaths: parseInteger(
      form.metricsStoreTopPaths,
      "metricsStoreTopPaths",
      CONFIG_FIELD_META.metricsStoreTopPaths.label,
    ),
  };
  for (const field of INTEGER_FIELDS) {
    const result = integerResults[field];
    if (!result.ok) {
      errors[field] = result.error;
    } else if (result.value !== initial[field]) {
      patch[field] = result.value;
      changedCount += 1;
    }
  }

  // 枚举与布尔
  if (form.logLevel !== initial.logLevel) {
    patch.logLevel = form.logLevel;
    changedCount += 1;
  }
  if (form.metricsEnabled !== initial.metricsEnabled) {
    patch.metricsEnabled = form.metricsEnabled;
    changedCount += 1;
  }

  return { errors, patch, changedCount };
}
