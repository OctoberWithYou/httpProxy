#!/usr/bin/env node
'use strict';
/**
 * TSE independent concurrency harness for WP-FE-0 (t26) — verifies the auth epoch
 * fix in the real web/src/lib/auth.tsx without modifying the product tree.
 *
 * How it works:
 *  - transpiles the real auth.tsx with the project's own TypeScript (in memory)
 *  - runs it against a minimal deterministic React hooks runtime (useState/useRef/
 *    useCallback/useMemo/useEffect/createContext) and controllable deferred mocks
 *    for authApi.session/login/logout and the global 401 handler
 *  - drives the scenarios listed by SE t23: A, A2, B, B2, C, D1, D2, D3
 *  - a sensitivity control removes every `authEpochRef.current += 1;` from an
 *    in-memory copy and asserts the stale probes then DO corrupt state (proves the
 *    harness can detect the original bug).
 *
 * Exit code 0 only when every check passes. Temporary evidence script; not shipped.
 */
const fs = require('fs');
const path = require('path');

const WEB = path.resolve(__dirname, '../../../../web');
const AUTH = path.join(WEB, 'src', 'lib', 'auth.tsx');
const ts = require(path.join(WEB, 'node_modules', 'typescript'));

let total = 0;
let failed = 0;
function check(name, cond, detail) {
  total += 1;
  if (cond) {
    console.log(`PASS ${name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${name}${detail !== undefined ? ' :: ' + JSON.stringify(detail) : ''}`);
  }
}

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const tick = () => new Promise((resolve) => setImmediate(resolve));
async function settle(n = 4) {
  for (let i = 0; i < n; i += 1) await tick();
}

function session(csrf) {
  return {
    user: { username: 'admin', role: 'admin' },
    csrfToken: csrf,
    expiresAt: '2026-12-21T00:00:00.000Z',
  };
}

function createRuntime() {
  const slots = [];
  let cursor = 0;
  let pendingEffects = [];
  let component = null;

  function depsChanged(prev, next) {
    if (!prev || !next) return true;
    if (prev.length !== next.length) return true;
    for (let i = 0; i < prev.length; i += 1) {
      if (!Object.is(prev[i], next[i])) return true;
    }
    return false;
  }

  const React = {
    createContext(defaultValue) {
      return { _currentValue: defaultValue, Provider: { $$typeof: 'Provider' } };
    },
    useContext(ctx) {
      return ctx._currentValue;
    },
    useState(initial) {
      const i = cursor++;
      if (!(i in slots)) {
        slots[i] = { value: typeof initial === 'function' ? initial() : initial };
      }
      const slot = slots[i];
      const set = (next) => {
        slot.value = typeof next === 'function' ? next(slot.value) : next;
      };
      return [slot.value, set];
    },
    useRef(initial) {
      const i = cursor++;
      if (!(i in slots)) slots[i] = { current: initial };
      return slots[i];
    },
    useCallback(fn, deps) {
      const i = cursor++;
      const prev = slots[i];
      if (!prev || depsChanged(prev.deps, deps)) slots[i] = { fn, deps };
      return slots[i].fn;
    },
    useMemo(fn, deps) {
      const i = cursor++;
      const prev = slots[i];
      if (!prev || depsChanged(prev.deps, deps)) slots[i] = { value: fn(), deps };
      return slots[i].value;
    },
    useEffect(fn, deps) {
      const i = cursor++;
      const prev = slots[i];
      if (!prev || depsChanged(prev.deps, deps)) pendingEffects.push({ idx: i, fn, deps });
    },
  };

  const jsx = (type, props) => ({ type, props });
  const jsxRuntime = { jsx, jsxs: jsx, Fragment: 'Fragment' };

  function render(Comp, props) {
    cursor = 0;
    pendingEffects = [];
    const tree = Comp(props);
    const effects = pendingEffects;
    pendingEffects = [];
    for (const ef of effects) {
      const prev = slots[ef.idx];
      if (prev && typeof prev.cleanup === 'function') prev.cleanup();
      const cleanup = ef.fn();
      slots[ef.idx] = { deps: ef.deps, cleanup: typeof cleanup === 'function' ? cleanup : undefined };
    }
    return tree;
  }

  return { React, jsxRuntime, render };
}

function loadProvider(runtime, api, transform) {
  let source = fs.readFileSync(AUTH, 'utf8');
  if (transform) source = transform(source);
  const out = ts.transpileModule(source, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2020,
      jsx: ts.JsxEmit.ReactJSX,
      esModuleInterop: true,
    },
    fileName: 'auth.tsx',
  });
  const req = (id) => {
    if (id === 'react') return runtime.React;
    if (id === 'react/jsx-runtime') return runtime.jsxRuntime;
    if (id === './api') return api;
    throw new Error(`unexpected require(${id}) in transpiled auth.tsx`);
  };
  const mod = { exports: {} };
  // eslint-disable-next-line no-new-func
  new Function('require', 'module', 'exports', out.outputText)(req, mod, mod.exports);
  if (typeof mod.exports.AuthProvider !== 'function') throw new Error('AuthProvider export not found');
  return mod.exports.AuthProvider;
}

class ApiClientError extends Error {
  constructor(status, code, message) {
    super(message || code);
    this.name = 'ApiClientError';
    this.status = status;
    this.code = code;
  }
}

function makeApi() {
  const api = { calls: { session: [], login: [], logout: [] }, unauthorized: null };
  api.ApiClientError = ApiClientError;
  api.authApi = {
    session: () => {
      const d = deferred();
      api.calls.session.push(d);
      return d.promise;
    },
    login: (payload) => {
      const d = deferred();
      api.calls.login.push({ payload, d });
      return d.promise;
    },
    logout: (token) => {
      const d = deferred();
      api.calls.logout.push({ token, d });
      return d.promise;
    },
  };
  api.setUnauthorizedHandler = (handler) => {
    api.unauthorized = handler;
  };
  api.getErrorMessage = (error, fallback) => (error && error.message ? error.message : fallback);
  return api;
}

function mount(transform) {
  const api = makeApi();
  const runtime = createRuntime();
  const Provider = loadProvider(runtime, api, transform);
  const m = { api, runtime, Provider };
  m.render = () => {
    const tree = runtime.render(Provider, { children: null });
    m.tree = tree;
    return tree.props.value;
  };
  m.view = () => m.render();
  m.ctx = m.render();
  return m;
}

async function main() {
  console.log(`auth source: ${AUTH}`);
  console.log(`typescript: ${ts.version} | node: ${process.version}`);

  // ---------- A: initial /login probe pending -> login success -> old 401 ----------
  {
    const m = mount();
    check('A.session_calls_after_mount==1', m.api.calls.session.length === 1, m.api.calls.session.length);
    const p1 = m.api.calls.session[0];
    const loginPromise = m.ctx.login('admin', 'test-pass');
    const loginD = m.api.calls.login[0].d;
    loginD.resolve(session('csrf-login'));
    await loginPromise;
    await settle();
    let v = m.view();
    check('A.logged_in_user', v.user && v.user.username === 'admin', v.user);
    check('A.logged_in_csrf', v.csrfToken === 'csrf-login', v.csrfToken);
    check('A.loading_false_after_login', v.loading === false, v.loading);
    // AppShell-like new probe while old P1 is still pending
    const p2 = m.ctx.refreshSession();
    check('A.new_probe_created', m.api.calls.session.length === 2, m.api.calls.session.length);
    const d2 = m.api.calls.session[1];
    // old probe P1 now returns 401 — must be dropped
    p1.reject(new ApiClientError(401, 'UNAUTHORIZED', 'session expired'));
    await settle();
    v = m.view();
    check('A.old_401_does_not_clear_user', v.user !== null && v.user.username === 'admin', v.user);
    check('A.old_401_does_not_clear_csrf', v.csrfToken === 'csrf-login', v.csrfToken);
    check('A.old_401_no_session_notice', v.sessionNotice === null, v.sessionNotice);
    check('A.old_401_no_session_error', v.sessionError === null, v.sessionError);
    // old finally must not clear the new probe ref: second call returns same promise, no new session call
    const p2again = v.refreshSession();
    check('A.new_probe_promise_dedupe_after_old_finally', p2again === p2 && m.api.calls.session.length === 2,
      { same: p2again === p2, sessions: m.api.calls.session.length });
    d2.resolve(session('csrf-after-p2'));
    await p2;
    await settle();
    v = m.view();
    check('A.new_probe_applies', v.user !== null && v.csrfToken === 'csrf-after-p2', v.csrfToken);
    check('A.loading_false_after_p2', v.loading === false, v.loading);
  }

  // ---------- A2: initial probe pending -> login success -> old network error ----------
  {
    const m = mount();
    const p1 = m.api.calls.session[0];
    const loginPromise = m.ctx.login('admin', 'test-pass');
    m.api.calls.login[0].d.resolve(session('csrf-a2'));
    await loginPromise;
    await settle();
    p1.reject(new Error('network down'));
    await settle();
    const v = m.view();
    check('A2.old_network_error_keeps_user', v.user !== null && v.user.username === 'admin', v.user);
    check('A2.old_network_error_keeps_csrf', v.csrfToken === 'csrf-a2', v.csrfToken);
    check('A2.old_network_error_no_session_error', v.sessionError === null, v.sessionError);
    check('A2.old_network_error_no_notice', v.sessionNotice === null, v.sessionNotice);
  }

  // ---------- B: probe pending -> logout completes -> old 200 must not restore ----------
  {
    const m = mount();
    m.api.calls.session[0].resolve(session('csrf-b'));
    await settle();
    let v = m.view();
    check('B.initial_logged_in', v.user !== null && v.csrfToken === 'csrf-b', v.csrfToken);
    const p2 = v.refreshSession();
    const d2 = m.api.calls.session[1];
    const logoutPromise = v.logout();
    const dl = m.api.calls.logout[0];
    check('B.logout_uses_memory_csrf', dl.token === 'csrf-b', dl.token);
    dl.d.resolve();
    await logoutPromise;
    await settle();
    v = m.view();
    check('B.logged_out_user_null', v.user === null && v.csrfToken === null, { user: v.user, csrf: v.csrfToken });
    check('B.logout_no_error_notice', v.sessionNotice === null && v.sessionError === null, { n: v.sessionNotice, e: v.sessionError });
    d2.resolve(session('csrf-stale'));
    await p2;
    await settle();
    v = m.view();
    check('B.stale_200_does_not_restore_user', v.user === null, v.user);
    check('B.stale_200_does_not_restore_csrf', v.csrfToken === null, v.csrfToken);
    check('B.stale_200_no_notice', v.sessionNotice === null, v.sessionNotice);
  }

  // ---------- B2: logout in flight -> old 200 arrives before finally clears ----------
  {
    const m = mount();
    m.api.calls.session[0].resolve(session('csrf-b2'));
    await settle();
    let v = m.view();
    check('B2.initial_logged_in', v.user !== null && v.csrfToken === 'csrf-b2', v.csrfToken);
    const p2 = v.refreshSession();
    const d2 = m.api.calls.session[1];
    const logoutPromise = v.logout();
    const dl = m.api.calls.logout[0];
    // old probe returns 200 while logout request is still in flight
    d2.resolve(session('csrf-stale-b2'));
    await p2;
    await settle();
    v = m.view();
    check('B2.inflight_stale_200_does_not_apply', v.csrfToken === 'csrf-b2', v.csrfToken);
    dl.d.resolve();
    await logoutPromise;
    await settle();
    v = m.view();
    check('B2.final_user_null', v.user === null && v.csrfToken === null, { user: v.user, csrf: v.csrfToken });
    check('B2.final_no_notice', v.sessionNotice === null && v.sessionError === null, { n: v.sessionNotice, e: v.sessionError });
  }

  // ---------- C: global 401 handler clears; old probe 200 dropped; new probe deduped ----------
  {
    const m = mount();
    m.api.calls.session[0].resolve(session('csrf-c'));
    await settle();
    let v = m.view();
    check('C.initial_logged_in', v.user !== null && v.csrfToken === 'csrf-c', v.csrfToken);
    const p3 = v.refreshSession();
    const d3 = m.api.calls.session[1];
    check('C.global_handler_registered', typeof m.api.unauthorized === 'function');
    m.api.unauthorized();
    v = m.view();
    check('C.handler_clears_user', v.user === null && v.csrfToken === null, { user: v.user, csrf: v.csrfToken });
    check('C.handler_sets_expired_notice', v.sessionNotice === '登录状态已失效，请重新登录', v.sessionNotice);
    // new probe after handler must not reuse the stale promise
    const q = v.refreshSession();
    check('C.new_probe_created', m.api.calls.session.length === 3, m.api.calls.session.length);
    const q2 = v.refreshSession();
    check('C.new_probe_dedupes', q2 === q && m.api.calls.session.length === 3,
      { same: q2 === q, sessions: m.api.calls.session.length });
    const dq = m.api.calls.session[2];
    d3.resolve(session('csrf-stale-c'));
    await p3;
    await settle();
    v = m.view();
    check('C.old_200_after_handler_ignored', v.user === null && v.csrfToken === null, { user: v.user, csrf: v.csrfToken });
    check('C.old_200_keeps_notice', v.sessionNotice === '登录状态已失效，请重新登录', v.sessionNotice);
    dq.resolve(session('csrf-c-new'));
    await q;
    await settle();
    v = m.view();
    check('C.new_probe_200_applies', v.user !== null && v.csrfToken === 'csrf-c-new', v.csrfToken);
  }

  // ---------- D: fresh boot 401 / network error / 200 ----------
  {
    const m = mount();
    m.api.calls.session[0].reject(new ApiClientError(401, 'UNAUTHORIZED', 'no session'));
    await settle();
    const v = m.view();
    check('D1.fresh_401_user_null', v.user === null && v.csrfToken === null, { user: v.user, csrf: v.csrfToken });
    check('D1.fresh_401_loading_false', v.loading === false, v.loading);
    check('D1.fresh_401_no_error_no_notice', v.sessionError === null && v.sessionNotice === null,
      { e: v.sessionError, n: v.sessionNotice });
  }
  {
    const m = mount();
    m.api.calls.session[0].reject(new Error('network unreachable'));
    await settle();
    const v = m.view();
    check('D2.fresh_network_user_null', v.user === null, v.user);
    check('D2.fresh_network_loading_false', v.loading === false, v.loading);
    check('D2.fresh_network_session_error', typeof v.sessionError === 'string' && v.sessionError.includes('network unreachable'),
      v.sessionError);
    check('D2.fresh_network_no_notice', v.sessionNotice === null, v.sessionNotice);
  }
  {
    const m = mount();
    m.api.calls.session[0].resolve(session('csrf-d'));
    await settle();
    const v = m.view();
    check('D3.fresh_200_user', v.user !== null && v.user.username === 'admin', v.user);
    check('D3.fresh_200_csrf', v.csrfToken === 'csrf-d', v.csrfToken);
    check('D3.fresh_200_loading_false', v.loading === false, v.loading);
    check('D3.fresh_200_no_error_no_notice', v.sessionError === null && v.sessionNotice === null,
      { e: v.sessionError, n: v.sessionNotice });
  }

  // ---------- Sensitivity control: strip every epoch increment in an in-memory copy ----------
  {
    let removed = 0;
    const stripEpoch = (src) => src.replace(/authEpochRef\.current \+= 1;/g, () => {
      removed += 1;
      return '/* epoch increment removed for TSE sensitivity control */';
    });
    const m = mount(stripEpoch);
    check('SENS.epoch_increments_removed>=4', removed >= 4, removed);
    const p1 = m.api.calls.session[0];
    const loginPromise = m.ctx.login('admin', 'test-pass');
    m.api.calls.login[0].d.resolve(session('csrf-login'));
    await loginPromise;
    await settle();
    p1.reject(new ApiClientError(401, 'UNAUTHORIZED', 'session expired'));
    await settle();
    const vA = m.view();
    check('SENS.A_without_epoch_stale_401_clears_new_session', vA.user === null,
      { user: vA.user, notice: vA.sessionNotice });
  }
  {
    const stripEpoch = (src) => src.replace(/authEpochRef\.current \+= 1;/g, '/* removed */');
    const m = mount(stripEpoch);
    m.api.calls.session[0].resolve(session('csrf-b'));
    await settle();
    let v = m.view();
    const p2 = v.refreshSession();
    const d2 = m.api.calls.session[1];
    const logoutPromise = v.logout();
    m.api.calls.logout[0].d.resolve();
    await logoutPromise;
    await settle();
    v = m.view();
    check('SENS.B_logged_out_first', v.user === null, v.user);
    d2.resolve(session('csrf-stale'));
    await p2;
    await settle();
    v = m.view();
    check('SENS.B_without_epoch_stale_200_restores_user', v.user !== null, v.user);
  }

  console.log(`AUTH_RACE_HARNESS_SUMMARY: checks=${total} failed=${failed}`);
  if (failed > 0) process.exitCode = 1;
}

main().catch((error) => {
  console.error('HARNESS_ERROR', error && error.stack ? error.stack : error);
  process.exitCode = 1;
});
