import type { ReactNode } from "react";
import { AppShell } from "@/components/AppShell";

/**
 * 受保护页面分组布局：所有管理页面共享 AppShell（侧边导航 + 顶栏 + 会话守卫）。
 * 子页面为客户端组件，数据全部通过同源 `/api` 获取。
 */
export default function AppLayout({ children }: { children: ReactNode }): ReactNode {
  return <AppShell>{children}</AppShell>;
}