/**
 * 封禁记录页纯模型：热加载说明文案、永久封禁判定、到期/剩余时间展示与错误消息格式化。
 * 规则来源：requirements R-134 / R-30 与 api-contract §4.6（`GET /api/bans` 返回内存当前生效记录）。
 */

import { ApiClientError, getErrorMessage } from "@/lib/api";
import { formatCountdown, formatDateTime, remainingSecondsUntil } from "@/lib/format";
import type { BanRecord } from "@/lib/types";

/** 页面显著说明：外部修改 bans.json 会被服务端自动热加载（≤2s），页面自动/手动刷新后可见。 */
export const BANS_HOT_RELOAD_NOTE =
  "封禁记录来自服务端当前内存中的生效状态：直接修改数据目录下的 bans.json 后，服务端会自动热加载（≤2s），无需重启；本页每 5 秒自动刷新（或点击「刷新」）即可看到新增、变更或删除后的记录。";

/** 永久封禁：permanent 为 true 或 stage=permanent。 */
export function isPermanentBan(record: Pick<BanRecord, "permanent" | "stage">): boolean {
  return record.permanent || record.stage === "permanent";
}

export interface BanExpiryDisplay {
  /** 到期时间（本地时区可读文本）；没有到期时间时为 null。 */
  expiresAt: string | null;
  /** 剩余时间/到期说明文本（永久封禁不含倒计时）。 */
  remainingText: string;
  /** 是否以弱化样式展示（未封禁/已到期/无到期时间），生效中的倒计时为 false。 */
  muted: boolean;
}

/**
 * 根据记录状态与当前本地时间计算「封禁到期 / 剩余时间」列：
 * - 永久封禁（permanent/stage=permanent）：不显示到期时间、不产生倒计时；
 * - 从未封禁（bannedUntil=null）：显示「尚未封禁」；
 * - active=true 且未到期：显示本地到期时间 + 「剩余 mm:ss / hh:mm:ss」倒计时（页面每秒用同一 nowMs 重算）；
 * - active=false 且存在 bannedUntil：显示到期时间 + 「已到期」（计数中无 bannedUntil 时为尚未封禁）；
 * - active=true 但本地时间已过 bannedUntil：显示「已到期（等待刷新）」直至下一次轮询更新 active。
 */
export function describeBanExpiry(record: BanRecord, nowMs: number): BanExpiryDisplay {
  if (isPermanentBan(record)) {
    return { expiresAt: null, remainingText: "无到期时间", muted: true };
  }
  if (!record.bannedUntil) {
    return { expiresAt: null, remainingText: "尚未封禁", muted: true };
  }
  const expiresAt = formatDateTime(record.bannedUntil);
  if (!record.active) {
    return { expiresAt, remainingText: "已到期", muted: true };
  }
  const remaining = remainingSecondsUntil(record.bannedUntil, nowMs);
  if (remaining <= 0) {
    return { expiresAt, remainingText: "已到期（等待刷新）", muted: true };
  }
  return { expiresAt, remainingText: `剩余 ${formatCountdown(remaining)}`, muted: false };
}

/** 封禁接口错误的消息格式化：附带错误码（如 INTERNAL_ERROR），其余异常回退 getErrorMessage。 */
export function describeBansError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    return `${error.message || fallback}（错误码：${error.code}）`;
  }
  return getErrorMessage(error, fallback);
}