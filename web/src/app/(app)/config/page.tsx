"use client";

import type { ReactNode } from "react";
import { ConfigForm } from "@/components/config/ConfigForm";

/**
 * 服务端配置页（WP-FE-2，路由 `/config`）。
 *
 * 展示并编辑 config.md §3 的 15 个可写配置项（管理入口与 TLS / 会话 / 日志与审计 / 指标四分区）与 4 个只读项；
 * 保存仅 PATCH 变更字段，成功刷新生效值与待重启徽标，失败按 422 details/409 映射到字段并保留输入。
 */
export default function ConfigPage(): ReactNode {
  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">服务端配置</h1>
          <p className="page-subtitle">
            管理入口与 TLS、会话、日志与审计、指标共 15 个可写配置项与 4 个只读部署项；标注「热生效」的项保存后立即生效，
            「重启生效」的项需重启服务端。
          </p>
        </div>
      </div>
      <ConfigForm />
    </div>
  );
}