"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Spinner } from "@/components/Spinner";
import { ApiClientError, getErrorMessage } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { formatCountdown } from "@/lib/format";

type Feedback =
  | { kind: "idle" }
  | { kind: "error"; message: string; remainingAttempts?: number }
  | { kind: "banned"; permanent: boolean; deadline: number | null; message: string };

function BrandIcon(): ReactNode {
  return (
    <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M4 9h14l-3-3" />
      <path d="M20 15H6l3 3" />
    </svg>
  );
}

function UserIcon(): ReactNode {
  return (
    <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <circle cx="12" cy="8" r="4" />
      <path d="M4 21c0-4 3.6-6.5 8-6.5s8 2.5 8 6.5" />
    </svg>
  );
}

function LockIcon(): ReactNode {
  return (
    <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <rect x="4" y="10.5" width="16" height="10" rx="2.2" />
      <path d="M8 10.5V7a4 4 0 0 1 8 0v3.5" />
      <line x1="12" y1="14.8" x2="12" y2="16.6" />
    </svg>
  );
}

function AlertIcon(): ReactNode {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <circle cx="12" cy="12" r="9" />
      <line x1="12" y1="7.5" x2="12" y2="13" />
      <circle cx="12" cy="16.4" r="1.05" fill="currentColor" stroke="none" />
    </svg>
  );
}

function BanIcon(): ReactNode {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <circle cx="12" cy="12" r="9" />
      <line x1="5.7" y1="5.7" x2="18.3" y2="18.3" />
    </svg>
  );
}

function InfoIcon(): ReactNode {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <circle cx="12" cy="12" r="9" />
      <line x1="12" y1="11" x2="12" y2="16.5" />
      <circle cx="12" cy="7.8" r="1.05" fill="currentColor" stroke="none" />
    </svg>
  );
}

/**
 * 登录页（不套 AppShell，不展示任何业务数据）。
 *
 * - 空用户名 / 空密码在前端拦截，不发送请求（不消耗尝试次数）。
 * - 401 INVALID_CREDENTIALS：显示「用户名或密码错误」与剩余尝试次数。
 * - 429 IP_BANNED：显示封禁提示与本地倒计时（基于响应 `retryAfterSeconds`，缺省回退 `lockedUntil`）；
 *   永久封禁显示「已永久封禁」；到期后仅恢复可提交状态，不自动重试提交。
 * - 提交期间禁用按钮防重复提交；成功后 `router.replace("/")`。
 * - 页面源码 / 静态 JS 中不包含任何默认账号口令。
 */
export default function LoginPage(): ReactNode {
  const router = useRouter();
  const { login, user, loading: authLoading, sessionNotice, clearSessionNotice } = useAuth();

  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [fieldErrors, setFieldErrors] = useState<{ username?: string; password?: string }>({});
  const [submitting, setSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const [feedback, setFeedback] = useState<Feedback>({ kind: "idle" });
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  // 已有有效会话时访问 /login：直接回到总览。
  useEffect(() => {
    if (!authLoading && user) router.replace("/");
  }, [authLoading, user, router]);

  // 临时封禁期间驱动本地倒计时（250ms 刷新，保证秒数边界及时更新）；卸载 / 状态变化时清理。
  // 起点时间 nowMs 在收到 429 的事件处理器中同步刷新，effect 只负责订阅定时器与清理。
  useEffect(() => {
    if (feedback.kind !== "banned" || feedback.permanent || feedback.deadline === null) return;
    const timer = window.setInterval(() => setNowMs(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [feedback]);

  const remainingSeconds =
    feedback.kind === "banned" && !feedback.permanent && feedback.deadline !== null
      ? Math.max(0, Math.ceil((feedback.deadline - nowMs) / 1000))
      : 0;
  const banExpired = feedback.kind === "banned" && !feedback.permanent && (feedback.deadline === null ? false : remainingSeconds <= 0);

  const handleSubmit = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (submittingRef.current) return;

      // 前端空值校验：不满足时不发请求（服务端对合法 JSON 的空字符串会计一次失败）。
      const nextErrors: { username?: string; password?: string } = {};
      if (username.trim() === "") nextErrors.username = "请输入用户名";
      if (password === "") nextErrors.password = "请输入密码";
      setFieldErrors(nextErrors);
      if (nextErrors.username || nextErrors.password) return;

      submittingRef.current = true;
      setSubmitting(true);
      setFeedback({ kind: "idle" });

      try {
        await login(username, password);
        clearSessionNotice();
        router.replace("/");
      } catch (error) {
        if (error instanceof ApiClientError && error.status === 401 && error.code === "INVALID_CREDENTIALS") {
          setFeedback({
            kind: "error",
            message: error.message || "用户名或密码错误",
            remainingAttempts: error.remainingAttempts,
          });
        } else if (error instanceof ApiClientError && error.status === 429 && error.code === "IP_BANNED") {
          const ban = error.ban;
          const permanent = ban?.permanent === true;
          const receivedAt = Date.now();
          let deadline: number | null = null;
          if (!permanent && ban) {
            // `retryAfterSeconds` 是相对服务端当前时刻的剩余秒数，不受客户端/服务端时钟偏差影响，优先使用；
            // 缺失时回退到绝对到期时间 `lockedUntil`。倒计时完全在本地计时，不自动重试提交。
            if (typeof ban.retryAfterSeconds === "number" && Number.isFinite(ban.retryAfterSeconds)) {
              deadline = receivedAt + Math.max(0, ban.retryAfterSeconds) * 1000;
            } else if (ban.lockedUntil) {
              const parsed = Date.parse(ban.lockedUntil);
              if (!Number.isNaN(parsed)) deadline = parsed;
            }
          }
          setNowMs(receivedAt);
          setFeedback({
            kind: "banned",
            permanent,
            deadline,
            message: permanent ? "登录失败次数过多，当前 IP 已被永久封禁" : "登录失败次数过多，当前 IP 已被临时封禁",
          });
        } else {
          setFeedback({ kind: "error", message: getErrorMessage(error, "登录失败，请稍后重试") });
        }
      } finally {
        submittingRef.current = false;
        setSubmitting(false);
      }
    },
    [username, password, login, clearSessionNotice, router],
  );

  const showSessionNotice = sessionNotice !== null && feedback.kind === "idle" && !submitting;

  return (
    <div className="login-page">
      <div className="login-bg-grid" aria-hidden="true" />
      <div className="login-shell">
        <div className="login-brand">
          <span className="login-logo" aria-hidden="true">
            <BrandIcon />
          </span>
          <span className="login-brand-text">
            <span className="login-brand-name">httpProxy</span>
            <span className="login-brand-sub">HTTPS 代理与隧道管理台</span>
          </span>
        </div>

        <div className="login-card">
          <h1 className="login-title">管理员登录</h1>
          <p className="login-desc">使用管理员账号登录，管理代理实例、服务端配置、指标与审计记录。</p>

          <form className="login-form" onSubmit={(event) => void handleSubmit(event)} noValidate>
            {showSessionNotice ? (
              <div className="alert alert-info" role="status">
                <span className="alert-icon">
                  <InfoIcon />
                </span>
                <div className="alert-content">
                  <p className="alert-title">会话提示</p>
                  <p className="alert-text">{sessionNotice}</p>
                </div>
              </div>
            ) : null}

            {feedback.kind === "error" ? (
              <div className="alert alert-error" role="alert">
                <span className="alert-icon">
                  <AlertIcon />
                </span>
                <div className="alert-content">
                  <p className="alert-title">登录失败</p>
                  <p className="alert-text">{feedback.message || "用户名或密码错误"}</p>
                  {typeof feedback.remainingAttempts === "number" ? (
                    <p className="alert-note">
                      剩余尝试次数：<strong>{feedback.remainingAttempts}</strong> 次
                    </p>
                  ) : null}
                </div>
              </div>
            ) : null}

            {feedback.kind === "banned" ? (
              feedback.permanent ? (
                <div className="alert alert-error" role="alert">
                  <span className="alert-icon">
                    <BanIcon />
                  </span>
                  <div className="alert-content">
                    <p className="alert-title">已永久封禁</p>
                    <p className="alert-text">{feedback.message}</p>
                    <p className="alert-note">封禁期间即使密码正确也无法登录。</p>
                  </div>
                </div>
              ) : banExpired ? (
                <div className="alert alert-info" role="status">
                  <span className="alert-icon">
                    <InfoIcon />
                  </span>
                  <div className="alert-content">
                    <p className="alert-title">封禁已到期</p>
                    <p className="alert-text">现在可以重新尝试登录（不会自动提交）。</p>
                  </div>
                </div>
              ) : (
                <div className="alert alert-warning" role="alert">
                  <span className="alert-icon">
                    <BanIcon />
                  </span>
                  <div className="alert-content">
                    <p className="alert-title">登录已临时封禁</p>
                    <p className="alert-text">{feedback.message}</p>
                    {feedback.deadline !== null ? (
                      <p className="alert-countdown">
                        剩余 <strong>{formatCountdown(remainingSeconds)}</strong> 后可重试
                      </p>
                    ) : (
                      <p className="alert-countdown">请稍后重试</p>
                    )}
                    <p className="alert-note">封禁期间即使密码正确也无法登录。</p>
                  </div>
                </div>
              )
            ) : null}

            <div className="login-field">
              <label htmlFor="login-username" className="login-label">
                用户名
              </label>
              <div className="login-input-wrap">
                <span className="login-input-icon" aria-hidden="true">
                  <UserIcon />
                </span>
                <input
                  id="login-username"
                  name="username"
                  type="text"
                  className={`login-input${fieldErrors.username ? " is-invalid" : ""}`}
                  value={username}
                  onChange={(event) => {
                    setUsername(event.target.value);
                    if (fieldErrors.username) setFieldErrors((previous) => ({ ...previous, username: undefined }));
                  }}
                  autoComplete="username"
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                  placeholder="请输入用户名"
                  aria-invalid={fieldErrors.username ? true : undefined}
                  aria-describedby={fieldErrors.username ? "login-username-error" : undefined}
                  disabled={submitting}
                  autoFocus
                />
              </div>
              {fieldErrors.username ? (
                <p id="login-username-error" className="login-field-error" role="alert">
                  {fieldErrors.username}
                </p>
              ) : null}
            </div>

            <div className="login-field">
              <label htmlFor="login-password" className="login-label">
                密码
              </label>
              <div className="login-input-wrap">
                <span className="login-input-icon" aria-hidden="true">
                  <LockIcon />
                </span>
                <input
                  id="login-password"
                  name="password"
                  type="password"
                  className={`login-input${fieldErrors.password ? " is-invalid" : ""}`}
                  value={password}
                  onChange={(event) => {
                    setPassword(event.target.value);
                    if (fieldErrors.password) setFieldErrors((previous) => ({ ...previous, password: undefined }));
                  }}
                  autoComplete="current-password"
                  placeholder="请输入密码"
                  aria-invalid={fieldErrors.password ? true : undefined}
                  aria-describedby={fieldErrors.password ? "login-password-error" : undefined}
                  disabled={submitting}
                />
              </div>
              {fieldErrors.password ? (
                <p id="login-password-error" className="login-field-error" role="alert">
                  {fieldErrors.password}
                </p>
              ) : null}
            </div>

            <button type="submit" className="btn btn-primary btn-lg btn-block login-submit" disabled={submitting}>
              {submitting ? (
                <>
                  <Spinner size={16} decorative />
                  <span>登录中…</span>
                </>
              ) : (
                "登录"
              )}
            </button>
          </form>
        </div>

        <p className="login-footer">仅限授权管理员访问 · 登录失败次数过多将按来源 IP 临时或永久封禁</p>
      </div>
    </div>
  );
}