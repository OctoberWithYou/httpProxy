"use client";

/**
 * 认证上下文（仅内存态）。
 *
 * - `user` / `csrfToken` / `expiresAt` 只保存在 React 内存状态中，绝不写入
 *   localStorage / sessionStorage / IndexedDB / Cookie / URL。
 * - 会话 Cookie 为 HttpOnly，由浏览器自动携带（fetch `credentials: "same-origin"`）。
 * - `refreshSession()` 在 AuthProvider 挂载时调用一次，AppShell 在首次挂载与路径变化时再次调用
 *   （并发调用会复用同一在途请求）。
 * - 认证代际（`authEpochRef`）：任何改变认证状态的事件（`applySession` / `clearSession` / login 成功 /
 *   logout 入口与清态）都会递增代际。`refreshSession()` 只在代际未变时回写结果；探测期间发生登录或登出时，
 *   迟到的旧探测（旧 200 / 旧 401 / 网络错误）一律丢弃，不得覆盖更新的认证状态。
 * - 任意受保护 API 返回 401 → 全局回调清空登录态并记录提示，由 AppShell 重定向到 `/login`。
 */

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ApiClientError, authApi, getErrorMessage, setUnauthorizedHandler } from "./api";
import type { LoginResponse, SessionResponse, User } from "./types";

export interface AuthContextValue {
  /** 当前登录用户；未登录为 `null`。 */
  user: User | null;
  /** 与当前会话绑定的 CSRF token（仅内存）；未登录为 `null`。 */
  csrfToken: string | null;
  /** 会话到期时间（UTC RFC3339）；未登录为 `null`。 */
  expiresAt: string | null;
  /** 首次会话探测是否仍在进行。 */
  loading: boolean;
  /** 会话探测因网络 / 5xx 失败时的可读错误；401 不算错误（即未登录）。 */
  sessionError: string | null;
  /** 会话失效提示（展示在登录页，例如「登录状态已失效，请重新登录」）。 */
  sessionNotice: string | null;
  /**
   * 登录：成功写入内存态并返回响应；失败抛出 `ApiClientError`
   * （401 INVALID_CREDENTIALS 带 failedCount / remainingAttempts，429 IP_BANNED 带 ban）。
   */
  login(username: string, password: string): Promise<LoginResponse>;
  /** 退出登录：调用 `POST /api/auth/logout`（带 CSRF），无论请求结果如何都会清除内存态。 */
  logout(): Promise<void>;
  /**
   * 重新探测会话；返回当前是否已认证。
   * 401 会清空状态（此前已登录时设置失效提示），网络/5xx 保留已有状态并设置 sessionError；
   * 探测期间若发生 login / logout 等认证状态变更，本次过期结果被直接丢弃（不写任何状态/提示）。
   */
  refreshSession(): Promise<boolean>;
  /** 清除登录页的会话失效提示。 */
  clearSessionNotice(): void;
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function useAuth(): AuthContextValue {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth 必须在 <AuthProvider> 内使用");
  return ctx;
}

const SESSION_EXPIRED_NOTICE = "登录状态已失效，请重新登录";

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<User | null>(null);
  const [csrfToken, setCsrfToken] = useState<string | null>(null);
  const [expiresAt, setExpiresAt] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [sessionNotice, setSessionNotice] = useState<string | null>(null);

  // 供回调 / 事件处理器读取最新值（避免闭包陈旧），不参与渲染。
  const userRef = useRef<User | null>(null);
  const csrfRef = useRef<string | null>(null);
  const mountedRef = useRef(true);
  const refreshPromiseRef = useRef<Promise<boolean> | null>(null);
  /**
   * 认证代际：每次认证状态实际变更（applySession / clearSession）或发起状态变更（login 成功 / logout）
   * 时递增。在途会话探测只有在其捕获的代际仍等于当前值时才允许写回状态。
   */
  const authEpochRef = useRef(0);

  const applySession = useCallback((session: { user: User; csrfToken: string; expiresAt: string }) => {
    // 新的认证状态落地 → 递增代际，使所有更早发出的会话探测作废。
    authEpochRef.current += 1;
    userRef.current = session.user;
    csrfRef.current = session.csrfToken;
    setUser(session.user);
    setCsrfToken(session.csrfToken);
    setExpiresAt(session.expiresAt);
    setSessionError(null);
  }, []);

  const clearSession = useCallback(() => {
    // 认证状态被清空 → 递增代际，使所有更早发出的会话探测作废（迟到 200 不得恢复登录态）。
    authEpochRef.current += 1;
    userRef.current = null;
    csrfRef.current = null;
    setUser(null);
    setCsrfToken(null);
    setExpiresAt(null);
  }, []);

  // 挂载 / 卸载生命周期 + 注册全局 401 回调。
  useEffect(() => {
    mountedRef.current = true;
    setUnauthorizedHandler(() => {
      // clearSession 内部递增代际；同时解除在途探测复用，使后续 refreshSession 发起新探测，
      // 而不是继续复用已被本次 401 作废的旧 Promise。
      refreshPromiseRef.current = null;
      clearSession();
      setSessionError(null);
      setSessionNotice(SESSION_EXPIRED_NOTICE);
    });
    return () => {
      mountedRef.current = false;
      setUnauthorizedHandler(null);
    };
  }, [clearSession]);

  const refreshSession = useCallback((): Promise<boolean> => {
    if (refreshPromiseRef.current) return refreshPromiseRef.current;

    // 发请求前捕获认证代际：探测期间若发生 login / logout / 清态（代际递增），
    // 本次探测即已过期，其迟到结果必须整体丢弃，不能覆盖更新的认证状态。
    const probeEpoch = authEpochRef.current;
    let promise: Promise<boolean> | null = null;

    promise = (async (): Promise<boolean> => {
      try {
        const session: SessionResponse = await authApi.session();
        if (!mountedRef.current || authEpochRef.current !== probeEpoch) {
          // 过期（或已卸载）的探测：不调用 applySession / setSessionError / setSessionNotice / setLoading，
          // 只返回当前真实登录态。
          return userRef.current !== null;
        }
        applySession(session); // 内部递增代际：本次探测完成，任何更早的探测也随之作废
        return true;
      } catch (error) {
        if (!mountedRef.current || authEpochRef.current !== probeEpoch) {
          // 过期探测的 401 / 网络错误同样丢弃：不清登录态、不写错误提示，只返回当前真实登录态。
          return userRef.current !== null;
        }
        if (error instanceof ApiClientError && error.status === 401) {
          const hadSession = userRef.current !== null;
          clearSession(); // 内部递增代际
          setSessionError(null);
          if (hadSession) setSessionNotice(SESSION_EXPIRED_NOTICE);
          return false;
        }
        // 网络 / 5xx：保留已有登录态（若有），把错误交给界面提示重试；不得渲染受保护数据的新状态。
        setSessionError(getErrorMessage(error, "无法验证登录状态，请检查网络或服务状态后重试"));
        return userRef.current !== null;
      } finally {
        // 只有仍是“当前在途探测”的 Promise 才能收尾：login / logout / 全局 401 会解除复用，
        // 旧探测不得清空新探测的 refreshPromiseRef，也不得把新探测期间的 loading 误置为 false。
        if (promise !== null && refreshPromiseRef.current === promise) {
          refreshPromiseRef.current = null;
          if (mountedRef.current) setLoading(false);
        }
      }
    })();

    refreshPromiseRef.current = promise;
    return promise;
  }, [applySession, clearSession]);

  // 首次挂载探测会话。
  useEffect(() => {
    void refreshSession();
  }, [refreshSession]);

  const login = useCallback(
    async (username: string, password: string): Promise<LoginResponse> => {
      const response = await authApi.login({ username, password });
      // 登录成功：立即递增认证代际并解除旧的会话探测复用，使任何更早发出的探测
      // （如打开 /login 时挂载发出的那次）返回 200/401/网络错误时都被丢弃。
      // 随后 applySession 还会再次递增代际，双重保证旧探测无法回写。
      authEpochRef.current += 1;
      refreshPromiseRef.current = null;
      if (mountedRef.current) {
        applySession(response); // 内部再次递增 authEpochRef
        setSessionNotice(null);
        setLoading(false);
      } else {
        userRef.current = response.user;
        csrfRef.current = response.csrfToken;
      }
      return response;
    },
    [applySession],
  );

  const logout = useCallback(async (): Promise<void> => {
    // 登出入口即递增代际并解除在途探测复用：登出请求期间或完成后，任何更早发出的会话探测
    // （旧 200 不得恢复登录态、旧 401 不得覆盖登出提示）都必须被丢弃。
    authEpochRef.current += 1;
    refreshPromiseRef.current = null;

    const token = csrfRef.current;
    let notice: string | null = null;
    try {
      if (token) {
        await authApi.logout(token);
      }
    } catch (error) {
      // 401：会话本已失效/已注销，目标已达成，无需额外提示。
      // 其它错误（网络 / 5xx）不静默吞掉：本地内存态仍会清除，但通过登录页提示告知用户服务器会话可能仍然有效。
      if (!(error instanceof ApiClientError && error.status === 401)) {
        notice = `已清除本地登录状态，但服务器注销请求失败（${getErrorMessage(error)}）。如为共享设备，请关闭浏览器。`;
      }
    } finally {
      if (mountedRef.current) {
        clearSession(); // 再次递增代际并清空内存态
        setSessionError(null);
        setSessionNotice(notice);
        setLoading(false);
      } else {
        authEpochRef.current += 1;
        userRef.current = null;
        csrfRef.current = null;
      }
    }
  }, [clearSession]);

  const clearSessionNotice = useCallback(() => setSessionNotice(null), []);

  const value = useMemo<AuthContextValue>(
    () => ({
      user,
      csrfToken,
      expiresAt,
      loading,
      sessionError,
      sessionNotice,
      login,
      logout,
      refreshSession,
      clearSessionNotice,
    }),
    [user, csrfToken, expiresAt, loading, sessionError, sessionNotice, login, logout, refreshSession, clearSessionNotice],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}
