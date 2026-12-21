"use client";

/**
 * 轮询 Hook：挂载立即执行 + 固定间隔轮询 + 手动 reload。
 *
 * 特性（architecture §10.5）：
 * - 默认间隔 5000ms；`enabled: false` 可暂停自动轮询（手动 `reload()` 仍可用）。
 * - 页面不可见（`document.hidden`）时暂停自动轮询，恢复可见时立即刷新一次（`pauseWhenHidden` 默认 true）。
 * - 并发防重入：同一代请求在途时，定时器与手动 reload 复用同一 Promise，不会重复发请求。
 * - 依赖变化 / 卸载时清理定时器与可见性监听，并忽略旧请求的迟到结果。
 * - 失败保留上一次成功数据（`data` 不清空），错误放在 `error` 中供界面显示非阻塞错误条。
 * - 401 由 api 层全局回调处理（清空登录态并跳转登录页），本 Hook 只记录 error。
 */

import { useCallback, useEffect, useRef, useState, type DependencyList } from "react";
import { isAbortError } from "./api";

export interface UsePollingOptions {
  /** 是否启用自动轮询（含挂载时的首次请求）。默认 true；暂停后仍可手动 `reload()`。 */
  enabled?: boolean;
  /** 页面不可见时暂停自动轮询，恢复可见时立即刷新。默认 true。 */
  pauseWhenHidden?: boolean;
  /** 挂载 / 依赖变化后是否立即请求一次。默认 true。 */
  immediate?: boolean;
}

export interface UsePollingResult<T> {
  /** 最近一次成功响应的数据；尚未成功时为 `null`。失败时保留旧值。 */
  data: T | null;
  /** 最近一次失败（成功后被清空）；尚未失败为 `null`。 */
  error: unknown | null;
  /** 首次加载中（尚无数据且正在请求）。 */
  loading: boolean;
  /** 任意请求进行中（含手动刷新）。 */
  refreshing: boolean;
  /** 最近一次成功更新的本地时间戳（毫秒）；尚未成功为 `null`。 */
  lastUpdatedAt: number | null;
  /**
   * 手动刷新：立即发起请求（不受 `enabled` / 页面不可见影响）。
   * 若同一代请求已在途则复用；返回的 Promise 在请求落定（成功或失败）后 resolve，不会 reject。
   */
  reload: () => Promise<void>;
}

interface InFlight {
  promise: Promise<void>;
  generation: number;
}

/**
 * 通用轮询 Hook。
 *
 * @param fn 请求函数；调用方可每次渲染传入新闭包（内部始终使用最新值）。
 * @param deps 依赖列表（如筛选条件）；任一元素变化会重启轮询并丢弃旧一代请求的迟到结果。
 * @param intervalMs 轮询间隔（毫秒，默认 5000；定时器最小 250ms，<= 0 关闭自动定时器）。
 * @param options 见 {@link UsePollingOptions}。
 * @returns 见 {@link UsePollingResult}。
 */
export function usePolling<T>(
  fn: () => Promise<T>,
  deps: DependencyList,
  intervalMs = 5000,
  options: UsePollingOptions = {},
): UsePollingResult<T> {
  const { enabled = true, pauseWhenHidden = true, immediate = true } = options;

  // 始终使用最新的请求函数（不因调用方每次渲染新建闭包而重启轮询）。
  // 在 effect 中同步 ref（而非渲染期写 ref），符合 React 对 ref 的约束；
  // 该 effect 声明在轮询 effect 之前，保证本轮提交先更新 fnRef 再发起请求。
  const fnRef = useRef(fn);
  useEffect(() => {
    fnRef.current = fn;
  });

  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<unknown | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [lastUpdatedAt, setLastUpdatedAt] = useState<number | null>(null);

  const mountedRef = useRef(true);
  /** 轮询“代”：依赖变化 / 卸载 / 暂停都会递增，用于丢弃旧请求的迟到结果。 */
  const generationRef = useRef(0);
  /** 当前代在途请求（用于定时器与手动 reload 的防重入）。 */
  const inFlightRef = useRef<InFlight | null>(null);
  /** 所有代仍在途的请求数（包括已被新代取代但尚未落定的旧请求），用于准确反映 refreshing。 */
  const activeRequestsRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const execute = useCallback((): Promise<void> => {
    const generation = generationRef.current;
    const existing = inFlightRef.current;
    if (existing && existing.generation === generation) {
      return existing.promise;
    }

    const token: InFlight = { promise: Promise.resolve(), generation };
    activeRequestsRef.current += 1;
    setRefreshing(true);

    token.promise = (async () => {
      try {
        const result = await fnRef.current();
        if (!mountedRef.current || generationRef.current !== generation) return;
        setData(result);
        setError(null);
        setLastUpdatedAt(Date.now());
      } catch (err) {
        if (!mountedRef.current || generationRef.current !== generation) return;
        // 被取消的请求（ABORTED）不算失败，不写入 error；其余错误交给界面显示错误条并保留旧数据。
        if (!isAbortError(err)) setError(err);
      } finally {
        activeRequestsRef.current = Math.max(0, activeRequestsRef.current - 1);
        if (inFlightRef.current === token) inFlightRef.current = null;
        if (mountedRef.current) setRefreshing(activeRequestsRef.current > 0);
      }
    })();

    inFlightRef.current = token;
    return token.promise;
  }, []);

  useEffect(() => {
    // 新一代轮询：使旧请求的迟到结果失效，并允许立即发起新请求。
    generationRef.current += 1;
    const generation = generationRef.current;
    inFlightRef.current = null;

    if (!enabled) return;

    const shouldPauseForVisibility = (): boolean =>
      pauseWhenHidden && typeof document !== "undefined" && document.visibilityState === "hidden";

    const tick = () => {
      if (generationRef.current !== generation) return;
      if (shouldPauseForVisibility()) return;
      // 在途时 execute 直接复用同一 Promise，天然防重入。
      void execute();
    };

    if (immediate && !shouldPauseForVisibility()) {
      void execute();
    }

    const timer = intervalMs > 0 ? window.setInterval(tick, Math.max(250, intervalMs)) : null;

    // 页面从后台恢复可见时立即补一次刷新（隐藏期间的定时 tick 已跳过）。
    const handleVisibilityChange = () => {
      if (generationRef.current !== generation) return;
      if (typeof document !== "undefined" && !document.hidden) void execute();
    };
    if (pauseWhenHidden && typeof document !== "undefined") {
      document.addEventListener("visibilitychange", handleVisibilityChange);
    }

    return () => {
      if (timer !== null) window.clearInterval(timer);
      if (pauseWhenHidden && typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", handleVisibilityChange);
      }
      // 仅当本代仍是最新代时递增，避免覆盖紧随其后启动的新一代轮询。
      if (generationRef.current === generation) generationRef.current += 1;
      inFlightRef.current = null;
    };
    // `deps` 由调用方声明（筛选条件等）；固定内部依赖列在末尾，保证依赖数组长度稳定。
    // 展开后数组长度在本调用点恒定，React 仅比较各元素是否变化。
    // 通用 Hook 无法静态展开调用方传入的 deps，这里是唯一必要的规则豁免（原因见上）。
    // eslint-disable-next-line react-hooks/exhaustive-deps -- deps 由调用方提供并展开，长度在本调用点恒定；内部依赖已显式列出
  }, [...deps, enabled, intervalMs, pauseWhenHidden, immediate, execute]);

  const reload = useCallback((): Promise<void> => execute(), [execute]);

  return {
    data,
    error,
    loading: refreshing && data === null,
    refreshing,
    lastUpdatedAt,
    reload,
  };
}