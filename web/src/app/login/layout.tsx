import type { Metadata } from "next";
import type { ReactNode } from "react";

export const metadata: Metadata = {
  title: "登录",
  description: "httpProxy 管理台管理员登录",
};

export default function LoginLayout({ children }: { children: ReactNode }): ReactNode {
  return children;
}