"use client";

import type { ReactNode } from "react";
import { AuditExplorer } from "@/components/audit/AuditExplorer";

/**
 * 审计页（WP-FE-3，路由 `/audit`，只读）。
 *
 * 展示审计事件（时间、操作者、来源 IP、动作中文 + 原始码、对象、结果徽标、详情 JSON 可展开）；
 * 支持固定 action 列表/结果/关键字筛选、刷新与 5 秒自动刷新、cursor 加载更多；不提供修改或删除控件。
 */
export default function AuditPage(): ReactNode {
  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">审计记录</h1>
          <p className="page-subtitle">
            查看管理员与系统操作的只读审计事件（默认最新在上）；支持动作、结果与关键字筛选、5 秒自动刷新、cursor 加载更多，详情 JSON 可展开查看。
          </p>
        </div>
      </div>
      <AuditExplorer />
    </div>
  );
}