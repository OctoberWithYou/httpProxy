"use client";

import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import type { AuditAction, AuditResult } from "@/lib/types";
import { AuditFeed } from "./AuditFeed";
import {
  AUDIT_ACTION_FILTER_OPTIONS,
  AUDIT_RESULT_FILTER_OPTIONS,
  hasActiveAuditFilters,
} from "./auditModel";
import styles from "./audit.module.css";

/**
 * 审计页交互主体（WP-FE-3，路由 `/audit`，数据来自 `GET /api/audit`，只读）。
 *
 * - 筛选：动作（全部 + 契约固定 12 个 action 码，中文 + 原始码）、结果（全部/成功/失败/拒绝）、
 *   关键字（不区分大小写匹配 action/target/actor/detail JSON；约 400ms 防抖，回车或「搜索」立即应用）。
 * - 筛选变化时以 `key` 重新挂载 AuditFeed，重置 cursor 分页、已加载的更早事件与详情展开状态。
 * - 不提供任何编辑/删除审计记录的控件。
 */
export function AuditExplorer(): ReactNode {
  const [action, setAction] = useState<AuditAction | "">("");
  const [result, setResult] = useState<AuditResult | "">("");
  const [keywordInput, setKeywordInput] = useState("");
  const [keyword, setKeyword] = useState("");

  // 非空关键字防抖：停止输入约 400ms 后自动应用；回车/搜索按钮立即应用。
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

  const filterActive = hasActiveAuditFilters(action, result, keyword);
  const canClear = filterActive || keywordInput.trim() !== "";

  const handleSearch = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setKeyword(keywordInput.trim());
  };

  const handleClear = () => {
    setKeywordInput("");
    setKeyword("");
    setAction("");
    setResult("");
  };

  return (
    <div className="stack">
      <form className={`card ${styles.filterCard}`} onSubmit={handleSearch} role="search" aria-label="审计筛选">
        <div className={styles.filterGrid}>
          <div className={styles.filterField}>
            <label htmlFor="audit-action" className={styles.filterLabel}>
              动作
            </label>
            <select
              id="audit-action"
              className="select"
              value={action}
              onChange={(event) => {
                const next = AUDIT_ACTION_FILTER_OPTIONS.find((option) => option.value === event.target.value);
                if (next) setAction(next.value);
              }}
            >
              {AUDIT_ACTION_FILTER_OPTIONS.map((option) => (
                <option key={option.value === "" ? "all" : option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
            <p className={styles.filterHint}>按契约固定 action 码精确筛选（登录、配置修改、实例操作、封禁热加载等）。</p>
          </div>

          <div className={styles.filterField}>
            <label htmlFor="audit-result" className={styles.filterLabel}>
              结果
            </label>
            <select
              id="audit-result"
              className="select"
              value={result}
              onChange={(event) => {
                const next = AUDIT_RESULT_FILTER_OPTIONS.find((option) => option.value === event.target.value);
                if (next) setResult(next.value);
              }}
            >
              {AUDIT_RESULT_FILTER_OPTIONS.map((option) => (
                <option key={option.value === "" ? "all" : option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
            <p className={styles.filterHint}>成功 success / 失败 failure / 拒绝 denied（锁定期的登录尝试记为 denied）。</p>
          </div>

          <div className={styles.filterField}>
            <label htmlFor="audit-keyword" className={styles.filterLabel}>
              关键字
            </label>
            <div className={styles.keywordRow}>
              <input
                id="audit-keyword"
                type="search"
                className="input"
                value={keywordInput}
                onChange={(event) => handleKeywordChange(event.target.value)}
                placeholder="搜索动作、对象、操作者或详情 JSON"
                autoComplete="off"
                spellCheck={false}
                aria-describedby="audit-keyword-hint"
              />
              <button type="submit" className="btn btn-primary btn-sm">
                搜索
              </button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={handleClear} disabled={!canClear}>
                清空筛选
              </button>
            </div>
            <p id="audit-keyword-hint" className={styles.filterHint}>
              输入停止约 0.4 秒后自动搜索；也可按回车或点击「搜索」立即执行。匹配 action、target、actor 或 detail 的 JSON 文本（不区分大小写）。
            </p>
          </div>
        </div>
      </form>

      <AuditFeed
        key={`${action}|${result}|${keyword}`}
        action={action}
        result={result}
        keyword={keyword}
        filterActive={filterActive}
      />
    </div>
  );
}
