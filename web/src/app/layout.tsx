import type { Metadata, Viewport } from "next";
import type { ReactNode } from "react";
import { ToastProvider } from "@/components/Toast";
import { AuthProvider } from "@/lib/auth";
import "./globals.css";

export const metadata: Metadata = {
  title: {
    default: "httpProxy 管理台",
    template: "%s · httpProxy 管理台",
  },
  description: "httpProxy 管理台：管理代理与隧道实例、服务端配置、指标、日志、审计与封禁记录。",
};

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  themeColor: "#0f172a",
};

/**
 * 根布局：`<html lang="zh-CN">` + 全局样式 + 内存态 AuthProvider + 全局 ToastProvider。
 * 所有资源（字体栈、图标 SVG、样式、脚本）均为本地打包，不请求任何外网资源。
 */
export default function RootLayout({ children }: { children: ReactNode }): ReactNode {
  return (
    <html lang="zh-CN">
      <body>
        <AuthProvider>
          <ToastProvider>{children}</ToastProvider>
        </AuthProvider>
      </body>
    </html>
  );
}