"use client";

import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { instancesApi } from "@/lib/api";
import { shortenId } from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { InstanceListResponse, LogLevel } from "@/lib/types";
import { LogsFeed } from "./LogsFeed";
import { LOG_LEVEL_FILTER_OPTIONS, hasActiveLogFilters } from "./logsModel";
import styles from "./logs.module.css";

/**
 * 运行日志页交互主体（WP-FE-3，路由 `/logs`，数据来自 `GET /api/logs`）。
 *
 * - 筛选：最低级别（全部/trace/debug/info/warn/error，语义为「≥ 该级别」）、实例（全部实例 + 各实例 UUID，
 *   来自 `GET /api/instances`）、关键字（匹配 message/module，约 400ms 防抖自动应用；回车或「搜索」立即应用）。
 * - 筛选变化时以 `key` 重新挂载 LogsFeed，重置 cursor 分页与已加载的更早页；「清空筛选」恢复默认。
 * - 列表展示、刷新/自动刷新、「加载更多」、空/错态由 LogsFeed 负责；错误条重试、加载中防重入。
 */
export function LogsExplorer(): ReactNode {
  const [level, setLevel] = useState<LogLevel | "">("");
  const [instanceId, setInstanceId] = useState("");
  const [keywordInput, setKeywordInput] = useState("");
  const [keyword, setKeyword] = useState("");

  // 非空关键字防抖：输入停止约 400ms 后自动应用；回车/搜索按钮立即应用。
  // 清空（空串/纯空白）由输入框 onChange 立即应用，无需等待防抖（见 handleKeywordChange）。
  useEffect(() => {
    const next = keywordInput.trim();
    if (next === "" || next === keyword) return;
    const timer = window.setTimeout(() => setKeyword(next), 400);
    return () => window.clearTimeout(timer);
  }, [keywordInput, keyword]);

  const handleKeywordChange = (value: string) => {
    setKeywordInput(value);
    // 清空关键字立即恢复全部（不等待 400ms 防抖）。
    if (value.trim() === "") setKeyword("");
  };

  const {
    data: instancesData,
    error: instancesError,
    refreshing: instancesRefreshing,
    reload: reloadInstances,
  } = usePolling<InstanceListResponse>(() => instancesApi.list(), [], 5000);

  const instances = instancesData?.items ?? [];
  const selectedKnown = instanceId === "" || instances.some((item) => item.id === instanceId);
  const filterActive = hasActiveLogFilters(level, keyword, instanceId);
  const canClear = filterActive || keywordInput.trim() !== "";

  const handleSearch = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setKeyword(keywordInput.trim());
  };

  const handleClear = () => {
    setKeywordInput("");
    setKeyword("");
    setLevel("");
    setInstanceId("");
  };

  return (
    <div className="stack">
      <form className={`card ${styles.filterCard}`} onSubmit={handleSearch} role="search" aria-label="日志筛选">
        <div className={styles.filterGrid}>
          <div className={styles.filterField}>
            <label htmlFor="logs-level" className={styles.filterLabel}>
              最低级别
            </label>
            <select
              id="logs-level"
              className="select"
              value={level}
              onChange={(event) => {
                const next = LOG_LEVEL_FILTER_OPTIONS.find((option) => option.value === event.target.value);
                if (next) setLevel(next.value);
              }}
            >
              {LOG_LEVEL_FILTER_OPTIONS.map((option) => (
                <option key={option.value === "" ? "all" : option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
            <p className={styles.filterHint}>返回不低于所选级别的日志：warn 包含 warn 与 error；error 仅包含 error。</p>
          </div>

          <div className={styles.filterField}>
            <label htmlFor="logs-instance" className={styles.filterLabel}>
              实例
            </label>
            <select
              id="logs-instance"
              className="select"
              value={instanceId}
              onChange={(event) => setInstanceId(event.target.value)}
            >
              <option value="">全部实例</option>
              {instances.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
              {!selectedKnown ? <option value={instanceId}>{`已选实例（${shortenId(instanceId)}）`}</option> : null}
            </select>
            {instancesError !== null ? (
              <p className={styles.filterError}>
                实例列表加载失败（仅显示全部实例）。
                <button
                  type="button"
                  className="btn btn-sm btn-ghost"
                  onClick={() => void reloadInstances()}
                  disabled={instancesRefreshing}
                >
                  重试
                </button>
              </p>
            ) : (
              <p className={styles.filterHint}>仅显示携带该实例 instanceId 的日志条目；无实例归属的日志在「全部实例」中可见。</p>
            )}
          </div>

          <div className={styles.filterField}>
            <label htmlFor="logs-keyword" className={styles.filterLabel}>
              关键字
            </label>
            <div className={styles.keywordRow}>
              <input
                id="logs-keyword"
                type="search"
                className="input"
                value={keywordInput}
                onChange={(event) => handleKeywordChange(event.target.value)}
                placeholder="按内容或模块搜索（大小写不敏感）"
                autoComplete="off"
                spellCheck={false}
                aria-describedby="logs-keyword-hint"
              />
              <button type="submit" className="btn btn-primary btn-sm">
                搜索
              </button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={handleClear} disabled={!canClear}>
                清空筛选
              </button>
            </div>
            <p id="logs-keyword-hint" className={styles.filterHint}>
              输入停止约 0.4 秒后自动搜索；也可按回车或点击「搜索」立即执行。匹配日志内容（message）或模块名（module）。
            </p>
          </div>
        </div>
      </form>

      <LogsFeed
        key={`${level}|${keyword}|${instanceId}`}
        level={level}
        keyword={keyword}
        instanceId={instanceId}
        filterActive={filterActive}
      />
    </div>
  );
}
