/**
 * 实例相关的展示格式化与 API 错误说明。
 */

import { ApiClientError, getErrorMessage } from "@/lib/api";
import type { Instance } from "@/lib/types";

/** 目标地址展示：`scheme://host:port`；IPv6 字面量自动加方括号。 */
export function formatInstanceTarget(
  instance: Pick<Instance, "targetScheme" | "targetHost" | "targetPort">,
): string {
  const host =
    instance.targetHost.includes(":") && !instance.targetHost.startsWith("[")
      ? `[${instance.targetHost}]`
      : instance.targetHost;
  return `${instance.targetScheme}://${host}:${instance.targetPort}`;
}

/** 按错误码补充的可读处置建议（追加在服务端消息与错误码之后）。 */
const ERROR_GUIDANCE: Record<string, string> = {
  PORT_IN_USE: "端口可能已被其他进程占用或无法绑定，请释放端口后重试。",
  PORT_CONFLICT:
    "端口冲突：本地监听端口 proxyPort 与 tunnelPort 必须互不相同，且不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突；targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验。",
  NAME_CONFLICT: "实例名称已存在（不区分大小写），请更换名称。",
  INSTANCE_RUNNING: "实例正在运行：请先停止实例后再修改结构字段或删除。",
  VALIDATION_FAILED: "请检查标红的字段后重试。",
  NOT_FOUND: "实例不存在或已被删除，请刷新列表。",
  CSRF_INVALID: "会话校验失败，请刷新页面后重试。",
  PAYLOAD_TOO_LARGE: "请求体过大，请减少填写内容后重试。",
};

/**
 * 把实例相关 API 异常格式化为中文说明：`{动作}失败：{message}（错误码：{code}）。{处置建议}`。
 * 非 `ApiClientError` 回退为 `getErrorMessage`。不包含任何敏感值。
 */
export function describeInstanceError(error: unknown, action: string): string {
  if (error instanceof ApiClientError) {
    const base = `${action}失败：${error.message}（错误码：${error.code}）`;
    const guidance = ERROR_GUIDANCE[error.code];
    return guidance ? `${base}。${guidance}` : base;
  }
  return `${action}失败：${getErrorMessage(error, "请稍后重试")}`;
}
