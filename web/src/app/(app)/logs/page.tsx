"use client";

import type { ReactNode } from "react";
import { LogsExplorer } from "@/components/logs/LogsExplorer";

/**
 * 运行日志页（WP-FE-3，路由 `/logs`）。
 *
 * 展示服务端运行日志（时间本地时区、级别徽标、模块、实例、内容；默认最新在上）；支持最低级别、
 * 关键字（防抖/回车/搜索）、实例筛选、刷新与 5 秒自动刷新、cursor「加载更多」、空/错态与防重入。
 */
export default function LogsPage(): ReactNode {
  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">运行日志</h1>
          <p className="page-subtitle">
            查看服务端运行日志（时间按本地时区显示，默认最新在上）；支持最低级别、关键字与实例筛选、5 秒自动刷新与 cursor 加载更多。
          </p>
        </div>
      </div>
      <LogsExplorer />
    </div>
  );
}