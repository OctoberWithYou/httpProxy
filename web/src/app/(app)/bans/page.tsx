"use client";

import type { ReactNode } from "react";
import { BansPanel } from "@/components/bans/BansPanel";

/**
 * 封禁记录页（WP-FE-3，路由 `/bans`，数据来自 `GET /api/bans`）。
 *
 * 展示服务端内存当前生效的封禁/失败计数记录（IP、累计失败次数、状态中文、封禁到期时间或剩余时间、更新时间）；
 * 页面显著说明「外部修改 bans.json 会被自动热加载（≤2s）」；支持刷新、5 秒自动刷新、空态与错误重试；
 * 不提供任何修改/删除封禁记录的控件（外部修改 bans.json 由服务端热加载）。
 */
export default function BansPage(): ReactNode {
  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">封禁记录</h1>
          <p className="page-subtitle">
            查看当前内存生效的封禁与失败计数记录；外部修改 bans.json 会自动热加载（≤2s），本页每 5 秒自动刷新或可手动刷新。
          </p>
        </div>
      </div>
      <BansPanel />
    </div>
  );
}