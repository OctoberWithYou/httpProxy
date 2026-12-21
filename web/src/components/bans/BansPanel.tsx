"use client";

import { useEffect, useState, type ReactNode } from "react";
import { CopyButton } from "@/components/CopyButton";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { bansApi, getErrorDetails } from "@/lib/api";
import {
  banStatusLabel,
  banStatusTone,
  formatDateTime,
  formatInt,
  formatTime,
} from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { BansResponse } from "@/lib/types";
import { BANS_HOT_RELOAD_NOTE, describeBanExpiry, describeBansError } from "./bansModel";
import styles from "./bans.module.css";

/**
 * 封禁记录面板（WP-FE-3，路由 `/bans`，数据来自 `GET /api/bans`）。
 *
 * - 显著说明：外部修改 `bans.json` 会被服务端自动热加载（≤2s），本页自动/手动刷新后可见。
 * - 列：IP（可复制）、累计失败次数、状态（计数中 / 1 分钟封禁中 / 10 分钟封禁中 / 永久封禁 / 已到期）、
 *   封禁到期时间（本地可读）或剩余时间（生效中的临时封禁每秒倒计时）、更新时间（记录 updatedAt）。
 * - 刷新按钮 + 自动刷新（5 秒，可取消）；加载中/空记录/错误态可见，错误可重试并保留旧数据。
 * - 永久封禁不显示到期时间、不产生倒计时；未封禁/已到期/永久记录以弱化样式展示。
 */
export function BansPanel(): ReactNode {
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const pollMs = autoRefresh ? 5000 : 0;

  const { data, error, refreshing, lastUpdatedAt, reload } = usePolling<BansResponse>(
    () => bansApi.list(),
    [],
    pollMs,
  );

  // 本地每秒推进 nowMs，仅用于剩余时间倒计时的展示；实际 active/到期由服务端与轮询结果为准。
  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const records = data?.records ?? [];
  // 首次 effect 执行前 refreshing=false；无数据且无错误时统一按加载中展示，避免闪现误导的暂不可用文案。
  const initialLoading = data === null && error === null;

  const handleRefresh = async () => {
    setNowMs(Date.now());
    await reload();
  };

  return (
    <div className="stack">
      <div className="alert alert-info" role="note">
        <div className="alert-content">
          <p className="alert-title">外部修改 bans.json 自动热加载（≤2s）</p>
          <p className="alert-text">{BANS_HOT_RELOAD_NOTE}</p>
        </div>
      </div>

      <section className="card" aria-labelledby="bans-list-title">
        <div className="card-header">
          <div>
            <h2 className="card-title" id="bans-list-title">
              封禁与失败计数记录
            </h2>
            <p className="card-subtitle">
              当前内存生效记录（GET /api/bans）· 共 {records.length} 条 · bans.json 最近加载：
              {data !== null ? formatDateTime(data.lastLoadedAt) : "—"}
            </p>
          </div>
          <div className={styles.listActions}>
            <span className={styles.updatedAt}>
              最近更新：{lastUpdatedAt !== null ? formatTime(lastUpdatedAt) : "—"}
            </span>
            <label className={styles.autoRefreshLabel} htmlFor="bans-auto-refresh">
              <input
                id="bans-auto-refresh"
                type="checkbox"
                className={`checkbox ${styles.autoRefreshCheckbox}`}
                checked={autoRefresh}
                onChange={(event) => setAutoRefresh(event.target.checked)}
              />
              自动刷新（5 秒）
            </label>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => void handleRefresh()}
              disabled={refreshing}
            >
              {refreshing ? <Spinner size={14} decorative /> : null}
              <span>{refreshing ? "刷新中…" : "刷新"}</span>
            </button>
          </div>
        </div>

        <div className="card-body">
          {error !== null ? (
            <div className={styles.bannerGap}>
              <ErrorBanner
                title="封禁记录加载失败"
                message={describeBansError(error, "无法加载封禁记录，请稍后重试")}
                details={getErrorDetails(error)}
                onRetry={() => void handleRefresh()}
                retrying={refreshing}
              />
            </div>
          ) : null}

          {initialLoading ? (
            <div className={styles.loadingBox} role="status">
              <Spinner size={24} label="正在加载封禁记录…" />
            </div>
          ) : data === null ? (
            <div className="empty-state">
              <p className="empty-state-title">暂无封禁记录</p>
              <p className="empty-state-text">封禁记录暂不可用，请点击上方「刷新」重试。</p>
            </div>
          ) : records.length === 0 ? (
            <div className="empty-state">
              <p className="empty-state-title">暂无封禁记录</p>
              <p className="empty-state-text">
                当前没有失败计数或封禁中的 IP；触发登录失败或外部修改 bans.json 并热加载后，记录会在此显示。
              </p>
            </div>
          ) : (
            <div className="table-wrap">
              <table className={`table ${styles.bansTable}`}>
                <caption className="sr-only">封禁与失败计数记录（服务端内存当前生效状态）</caption>
                <thead>
                  <tr>
                    <th scope="col">IP</th>
                    <th scope="col" className={styles.numCell}>
                      累计失败次数
                    </th>
                    <th scope="col">状态</th>
                    <th scope="col">封禁到期 / 剩余时间</th>
                    <th scope="col">更新时间</th>
                  </tr>
                </thead>
                <tbody>
                  {records.map((record) => {
                    const expiry = describeBanExpiry(record, nowMs);
                    return (
                      <tr key={record.ip}>
                        <td className={styles.ipCell}>
                          <div className={styles.ipRow}>
                            <code>{record.ip}</code>
                            <CopyButton
                              text={record.ip}
                              label="复制"
                              copiedLabel="已复制"
                              errorLabel="复制失败"
                              className="btn btn-ghost btn-sm"
                            />
                          </div>
                        </td>
                        <td className={styles.numCell}>{formatInt(record.failedCount)}</td>
                        <td>
                          <StatusBadge tone={banStatusTone(record)} dot>
                            {banStatusLabel(record)}
                          </StatusBadge>
                        </td>
                        <td className={styles.expiryCell}>
                          {expiry.expiresAt !== null ? (
                            <div className={styles.expiresAt} title={record.bannedUntil ?? undefined}>
                              {`到期：${expiry.expiresAt}`}
                            </div>
                          ) : null}
                          <div className={expiry.muted ? styles.remainingMuted : styles.remainingActive}>
                            {expiry.remainingText}
                          </div>
                        </td>
                        <td className={styles.timeCell}>
                          <time dateTime={record.updatedAt} title={record.updatedAt}>
                            {formatDateTime(record.updatedAt)}
                          </time>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
