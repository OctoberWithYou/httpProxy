import type { NextConfig } from "next";

/**
 * 管理台仅做静态导出：`next build` 产出 `web/out/`（纯静态 HTML/JS/CSS），
 * 由 Rust 服务端同源托管并做 SPA 回退；运行时不依赖 Node。
 */
const nextConfig: NextConfig = {
  output: "export",
  images: { unoptimized: true },
  trailingSlash: false,
  reactStrictMode: true,
};

export default nextConfig;