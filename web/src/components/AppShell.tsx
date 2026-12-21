"use client";

import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { useAuth } from "@/lib/auth";
import { Spinner } from "./Spinner";

interface NavItem {
  href: string;
  label: string;
  icon: ReactNode;
}

function SvgIcon({ children }: { children: ReactNode }): ReactNode {
  return (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

const NAV_ITEMS: NavItem[] = [
  {
    href: "/",
    label: "总览",
    icon: (
      <SvgIcon>
        <rect x="3" y="3" width="7.5" height="7.5" rx="1.8" />
        <rect x="13.5" y="3" width="7.5" height="7.5" rx="1.8" />
        <rect x="3" y="13.5" width="7.5" height="7.5" rx="1.8" />
        <rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.8" />
      </SvgIcon>
    ),
  },
  {
    href: "/instances",
    label: "实例",
    icon: (
      <SvgIcon>
        <rect x="3" y="4" width="18" height="7" rx="2" />
        <rect x="3" y="13" width="18" height="7" rx="2" />
        <line x1="7" y1="7.5" x2="7.02" y2="7.5" />
        <line x1="7" y1="16.5" x2="7.02" y2="16.5" />
      </SvgIcon>
    ),
  },
  {
    href: "/config",
    label: "配置",
    icon: (
      <SvgIcon>
        <line x1="4" y1="6" x2="20" y2="6" />
        <circle cx="9" cy="6" r="2.2" fill="var(--sidebar-bg, #0f172a)" />
        <line x1="4" y1="12" x2="20" y2="12" />
        <circle cx="15" cy="12" r="2.2" fill="var(--sidebar-bg, #0f172a)" />
        <line x1="4" y1="18" x2="20" y2="18" />
        <circle cx="8" cy="18" r="2.2" fill="var(--sidebar-bg, #0f172a)" />
      </SvgIcon>
    ),
  },
  {
    href: "/metrics",
    label: "指标",
    icon: (
      <SvgIcon>
        <polyline points="3 17 9 11 13 14 21 6" />
        <polyline points="15 6 21 6 21 12" />
      </SvgIcon>
    ),
  },
  {
    href: "/logs",
    label: "日志",
    icon: (
      <SvgIcon>
        <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
        <polyline points="14 3 14 8 19 8" />
        <line x1="9" y1="13" x2="15" y2="13" />
        <line x1="9" y1="17" x2="13" y2="17" />
      </SvgIcon>
    ),
  },
  {
    href: "/audit",
    label: "审计",
    icon: (
      <SvgIcon>
        <path d="M12 3l7 3v5c0 4.5-2.8 8.3-7 10-4.2-1.7-7-5.5-7-10V6z" />
        <polyline points="9 12 11 14 15 10" />
      </SvgIcon>
    ),
  },
  {
    href: "/bans",
    label: "封禁",
    icon: (
      <SvgIcon>
        <circle cx="12" cy="12" r="9" />
        <line x1="5.7" y1="5.7" x2="18.3" y2="18.3" />
      </SvgIcon>
    ),
  },
];

function BrandIcon(): ReactNode {
  return (
    <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M4 9h14l-3-3" />
      <path d="M20 15H6l3 3" />
    </svg>
  );
}

function LogoutIcon(): ReactNode {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
      <polyline points="16 17 21 12 16 7" />
      <line x1="21" y1="12" x2="9" y2="12" />
    </svg>
  );
}

function isActivePath(href: string, pathname: string): boolean {
  if (href === "/") return pathname === "/";
  return pathname === href || pathname.startsWith(`${href}/`);
}

/**
 * 管理台外壳：
 * - 挂载与路径变化时调用 `refreshSession()`（AuthProvider 已对并发请求去重）。
 * - 未登录 / 会话失效 → 重定向 `/login`，期间不渲染任何受保护内容。
 * - 会话探测因网络 / 5xx 失败 → 显示可重试的错误面板（不渲染受保护内容）。
 * - 已登录 → 侧边导航（7 项，当前项高亮）+ 顶栏（当前用户 + 退出登录）+ 子页面。
 */
export function AppShell({ children }: { children: ReactNode }): ReactNode {
  const { user, loading, sessionError, refreshSession, logout } = useAuth();
  const router = useRouter();
  const pathname = usePathname() || "/";
  const [loggingOut, setLoggingOut] = useState(false);
  const [retrying, setRetrying] = useState(false);

  // 首次挂载与每次路径变化时校验会话（401 → 清空登录态 → 下方重定向）。
  useEffect(() => {
    void refreshSession();
  }, [pathname, refreshSession]);

  // 未登录且会话探测已完成（非网络错误）→ 跳转登录页。
  const shouldRedirect = !loading && !user && !sessionError;
  useEffect(() => {
    if (shouldRedirect) router.replace("/login");
  }, [shouldRedirect, router]);

  const handleRetrySession = useCallback(async () => {
    if (retrying) return;
    setRetrying(true);
    try {
      await refreshSession();
    } finally {
      setRetrying(false);
    }
  }, [refreshSession, retrying]);

  const handleLogout = useCallback(async () => {
    if (loggingOut) return;
    setLoggingOut(true);
    try {
      await logout();
    } finally {
      router.replace("/login");
    }
  }, [loggingOut, logout, router]);

  // 1) 首次会话探测中：不渲染子页面。
  if (loading) {
    return (
      <div className="auth-screen">
        <div className="auth-screen-card" role="status" aria-live="polite">
          <Spinner size={28} label="正在验证登录状态…" />
        </div>
      </div>
    );
  }

  // 2) 未登录：重定向中或显示会话探测错误（均不渲染受保护数据）。
  if (!user) {
    return (
      <div className="auth-screen">
        <div className="auth-screen-card">
          {sessionError ? (
            <>
              <div className="auth-screen-icon is-error" aria-hidden="true">
                !
              </div>
              <h1 className="auth-screen-title">无法验证登录状态</h1>
              <p className="auth-screen-text">{sessionError}</p>
              <div className="auth-screen-actions">
                <button type="button" className="btn btn-primary" onClick={() => void handleRetrySession()} disabled={retrying}>
                  {retrying ? (
                    <>
                      <Spinner size={14} decorative />
                      <span>重试中…</span>
                    </>
                  ) : (
                    "重试"
                  )}
                </button>
                <Link href="/login" className="btn btn-secondary">
                  前往登录页
                </Link>
              </div>
            </>
          ) : (
            <Spinner size={24} label="正在前往登录页…" />
          )}
        </div>
      </div>
    );
  }

  // 3) 已登录：渲染外壳 + 子页面。
  const currentItem = NAV_ITEMS.find((item) => isActivePath(item.href, pathname));

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main-content">
        跳到主要内容
      </a>

      <aside className="app-sidebar" aria-label="主导航">
        <div className="sidebar-brand">
          <span className="sidebar-logo" aria-hidden="true">
            <BrandIcon />
          </span>
          <span className="sidebar-brand-text">
            <span className="sidebar-brand-name">httpProxy</span>
            <span className="sidebar-brand-sub">管理台</span>
          </span>
        </div>

        <nav className="sidebar-nav" aria-label="管理台导航">
          <p className="sidebar-section-label">管理</p>
          {NAV_ITEMS.map((item) => {
            const active = isActivePath(item.href, pathname);
            return (
              <Link
                key={item.href}
                href={item.href}
                className={`sidebar-link${active ? " is-active" : ""}`}
                aria-current={active ? "page" : undefined}
                title={item.label}
              >
                <span className="sidebar-icon" aria-hidden="true">
                  {item.icon}
                </span>
                <span>{item.label}</span>
              </Link>
            );
          })}
        </nav>

        <div className="sidebar-footer">
          <p className="sidebar-footer-title">httpProxy 管理台</p>
          <p className="sidebar-footer-text">会话仅保存在内存中，请通过 HTTPS 访问。</p>
        </div>
      </aside>

      <div className="app-main">
        <header className="app-topbar">
          <div className="topbar-title">
            <span className="topbar-title-muted">管理台</span>
            <span className="topbar-title-sep" aria-hidden="true">
              /
            </span>
            <span>{currentItem?.label ?? "页面"}</span>
          </div>

          <div className="topbar-user">
            <span className="user-chip" title={`当前用户：${user.username}`}>
              <span className="user-avatar" aria-hidden="true">
                {user.username.slice(0, 1).toUpperCase()}
              </span>
              <span className="user-name">{user.username}</span>
            </span>
            <button type="button" className="btn btn-secondary btn-sm topbar-logout" onClick={() => void handleLogout()} disabled={loggingOut}>
              {loggingOut ? <Spinner size={14} decorative /> : <LogoutIcon />}
              <span>{loggingOut ? "正在退出…" : "退出登录"}</span>
            </button>
          </div>
        </header>

        <main id="main-content" className="app-content" tabIndex={-1}>
          {children}
        </main>
      </div>
    </div>
  );
}