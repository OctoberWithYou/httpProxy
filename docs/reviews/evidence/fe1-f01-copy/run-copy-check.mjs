// t65 · WP-FE-1 F-01 low copy fix — reproducible assertion script.
// Loads the REAL web/src/components/instance/instancePresentation.ts (transpiled with the repo's own typescript;
// no new dependencies) together with the real lib/api.ts so describeInstanceError() runs against actual ApiClientError.
// Verifies:
//   - ERROR_GUIDANCE.PORT_CONFLICT (via describeInstanceError) contains the corrected guidance:
//       local listen ports proxyPort/tunnelPort must differ, must not conflict with adminPort or other instances'
//       proxyPort/tunnelPort; targetPort belongs to the target service and does NOT participate in local port conflict checks.
//   - The misleading old wording ("目标端口需互不相同" / "代理端口、隧道端口与目标端口…") is gone.
//   - All other error-code guidance texts and the describeInstanceError formatting/fallback behavior are unchanged.
//   - formatInstanceTarget behavior is unchanged.
//   - The built output (web/out/_next/static) contains the new sentence and not the old one (after `npm run build`).
// Run from repo new/:  node docs/reviews/evidence/fe1-f01-copy/run-copy-check.mjs
// Output: JSON summary on stdout; PASS/FAIL lines on stderr; exit 0 iff all checks pass.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const newRoot = path.resolve(scriptDir, "../../../..");
const webRoot = path.join(newRoot, "web");
const srcRoot = path.join(webRoot, "src");
const presentationPath = path.join(srcRoot, "components/instance/instancePresentation.ts");
const requireFromWeb = createRequire(path.join(webRoot, "package.json"));
const ts = requireFromWeb("typescript");

// ---- minimal TypeScript loader (real source files; @/… -> web/src/…) ----
const moduleCache = new Map();
function resolveImport(fromFile, request) {
  let base;
  if (request.startsWith("@/")) base = path.join(srcRoot, request.slice(2));
  else if (request.startsWith(".")) base = path.resolve(path.dirname(fromFile), request);
  else throw new Error(`Unexpected external import "${request}" from ${fromFile}`);
  const candidates = [base, `${base}.ts`, `${base}.tsx`, path.join(base, "index.ts")];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) return candidate;
  }
  throw new Error(`Cannot resolve "${request}" from ${fromFile}`);
}
function loadTs(filePath) {
  const cached = moduleCache.get(filePath);
  if (cached) return cached.exports;
  const source = fs.readFileSync(filePath, "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
    fileName: filePath,
  });
  const module = { exports: {} };
  moduleCache.set(filePath, module);
  const localRequire = (request) => {
    if (request.startsWith("@/") || request.startsWith(".")) return loadTs(resolveImport(filePath, request));
    return requireFromWeb(request);
  };
  const wrapper = vm.runInThisContext(
    `(function (exports, require, module, __filename, __dirname) {\n${compiled.outputText}\n})`,
    { filename: filePath },
  );
  wrapper(module.exports, localRequire, module, filePath, path.dirname(filePath));
  return module.exports;
}

const api = loadTs(path.join(srcRoot, "lib/api.ts"));
const presentation = loadTs(presentationPath);
const { ApiClientError } = api;
const { describeInstanceError, formatInstanceTarget } = presentation;

const sourceText = fs.readFileSync(presentationPath, "utf8");
const results = [];
function assert(condition, message) {
  if (!condition) throw new Error(message);
}
function check(id, name, fn) {
  try {
    fn();
    results.push({ id, name, ok: true });
    console.error(`PASS ${id} ${name}`);
  } catch (error) {
    const message = String(error && error.message ? error.message : error);
    results.push({ id, name, ok: false, error: message });
    console.error(`FAIL ${id} ${name} :: ${message}`);
  }
}
const makeError = (code, message = "服务端消息", status = 409) => new ApiClientError({ status, code, message });
const portConflictOutput = describeInstanceError(makeError("PORT_CONFLICT", "端口冲突"), "保存实例");
const expectedNewGuidance =
  "端口冲突：本地监听端口 proxyPort 与 tunnelPort 必须互不相同，且不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突；targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验。";
// ERROR_GUIDANCE is module-private; recover the PORT_CONFLICT guidance from the real output after the documented prefix.
const outputPrefix = "保存实例失败：端口冲突（错误码：PORT_CONFLICT）。";
const guidance = portConflictOutput.startsWith(outputPrefix) ? portConflictOutput.slice(outputPrefix.length) : "";
const OLD_PHRASE = "代理端口、隧道端口与目标端口需互不相同";
const OLD_TAIL = "且不能与管理端口或其他实例的端口冲突";

// ===========================================================================
// C01 — source-level: new wording present, old wording gone
// ===========================================================================
check("C01", "源码包含修正后的 PORT_CONFLICT 指引（proxyPort/tunnelPort/adminPort/targetPort 语义），不再包含旧误导文案", () => {
  assert(sourceText.includes(expectedNewGuidance), "source must contain the exact corrected guidance text");
  assert(!sourceText.includes(OLD_PHRASE), `old phrase still present: ${OLD_PHRASE}`);
  assert(!sourceText.includes("代理端口、隧道端口与目标端口"), "old combined phrase still present");
  assert(sourceText.includes("targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验"), "targetPort clarification missing from source");
});
check("C02", "describeInstanceError(PORT_CONFLICT) 输出 = 前缀 + 新指引（真实 ApiClientError 实例，错误码/消息格式不变）", () => {
  assert(guidance === expectedNewGuidance, `guidance mismatch:\nactual  : ${guidance}\nexpected: ${expectedNewGuidance}`);
  assert(portConflictOutput === `${outputPrefix}${expectedNewGuidance}`, "full formatted PORT_CONFLICT output mismatch");
});
check("C03", "正向断言：本地监听端口 proxyPort 与 tunnelPort 必须互不相同", () => {
  assert(guidance.includes("本地监听端口 proxyPort 与 tunnelPort 必须互不相同"), `missing local-listen-port distinct rule: ${guidance}`);
});
check("C04", "正向断言：不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突", () => {
  assert(guidance.includes("不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突"), `missing conflict rule: ${guidance}`);
});
check("C05", "正向断言：targetPort 属于目标服务实际监听的端口（不要求与本地端口互异/不冲突）", () => {
  assert(guidance.includes("targetPort 属于目标服务实际监听的端口"), "missing targetPort ownership clarification");
});
check("C06", "正向断言：targetPort 不参与本地端口冲突校验", () => {
  assert(guidance.includes("不参与本地端口冲突校验"), "missing targetPort exclusion from local conflict validation");
});
check("C07", "负向断言：不再出现「目标端口需互不相同/不冲突」等误导表述", () => {
  assert(!guidance.includes("目标端口"), `guidance still mentions 目标端口: ${guidance}`);
  assert(!guidance.includes("代理端口、隧道端口与目标端口"), "old wording present");
  assert(!guidance.includes(OLD_PHRASE) && !guidance.includes(OLD_TAIL), "old wording fragments present");
  assert(!/targetPort[^。；]{0,14}(需互不相同|必须互不相同|不能与|不得与)/.test(guidance), `targetPort still constrained as local port: ${guidance}`);
  assert(!/proxyPort、tunnelPort(与|和)targetPort/.test(guidance), "targetPort grouped with local listen ports");
});
check("C08", "新指引以句号结束、不含旧文案残留，且未误写「代理端口/隧道端口」旧称", () => {
  assert(guidance.endsWith("。"), "guidance should end with 。");
  assert(!guidance.includes("代理端口"), "old wording 代理端口 should not remain");
  assert(!guidance.includes("隧道端口"), "old wording 隧道端口 should not remain");
  assert(!guidance.includes("targetPort 与"), "targetPort must not be paired with local ports");
});

// ===========================================================================
// C09 — other error codes' guidance texts unchanged (byte-for-byte expectations from pre-fix baseline)
// ===========================================================================
const OTHER_GUIDANCE = {
  PORT_IN_USE: "端口可能已被其他进程占用或无法绑定，请释放端口后重试。",
  NAME_CONFLICT: "实例名称已存在（不区分大小写），请更换名称。",
  INSTANCE_RUNNING: "实例正在运行：请先停止实例后再修改结构字段或删除。",
  VALIDATION_FAILED: "请检查标红的字段后重试。",
  NOT_FOUND: "实例不存在或已被删除，请刷新列表。",
  CSRF_INVALID: "会话校验失败，请刷新页面后重试。",
  PAYLOAD_TOO_LARGE: "请求体过大，请减少填写内容后重试。",
};
for (const [code, expected] of Object.entries(OTHER_GUIDANCE)) {
  check(`C09-${code}`, `其他错误码文案不变：${code}`, () => {
    const actual = describeInstanceError(makeError(code, "服务端消息"), "操作");
    const want = `操作失败：服务端消息（错误码：${code}）。${expected}`;
    assert(actual === want, `expected "${want}", got "${actual}"`);
  });
}
check("C10", "未知错误码不追加处置建议（行为不变）", () => {
  const actual = describeInstanceError(makeError("INTERNAL_ERROR", "内部错误", 500), "操作");
  assert(actual === "操作失败：内部错误（错误码：INTERNAL_ERROR）", `unexpected: ${actual}`);
});
check("C11", "非 ApiClientError 回退 getErrorMessage（行为不变）", () => {
  const actual = describeInstanceError(new Error("network down"), "启动");
  assert(actual === "启动失败：network down", `unexpected fallback: ${actual}`);
});
check("C12", "formatInstanceTarget 行为不变（IPv4/IPv6 格式化）", () => {
  assert(formatInstanceTarget({ targetScheme: "http", targetHost: "127.0.0.1", targetPort: 8080 }) === "http://127.0.0.1:8080", "IPv4 target format changed");
  assert(formatInstanceTarget({ targetScheme: "https", targetHost: "::1", targetPort: 8443 }) === "https://[::1]:8443", "IPv6 target format changed");
  assert(formatInstanceTarget({ targetScheme: "http", targetHost: "[::1]", targetPort: 80 }) === "http://[::1]:80", "bracketed IPv6 target format changed");
});
check("C13", "演示输出绑定：PORT_CONFLICT 文案不再引导修改 targetPort（错误码匹配时仍给出处置建议）", () => {
  assert(portConflictOutput.includes("错误码：PORT_CONFLICT"), "error code missing");
  assert(portConflictOutput.includes("targetPort 属于目标服务实际监听的端口"), "targetPort ownership sentence missing from describeInstanceError output");
  assert(/targetPort[^。；]*不参与本地端口冲突校验/.test(portConflictOutput), "targetPort exclusion sentence missing from output");
  assert(!/修改[^。；]*targetPort|targetPort[^。；]*(修改|更换|互不相同|不能与)/.test(portConflictOutput), `misleading targetPort instruction found: ${portConflictOutput}`);
});

// ===========================================================================
// C14 — built output (after `npm run build`) contains the new sentence, not the old wording
// ===========================================================================
check("C14", "构建产物 web/out/_next/static 含新文案、不含旧文案（若已存在构建产物）", () => {
  const outStatic = path.join(webRoot, "out/_next/static");
  if (!fs.existsSync(outStatic)) {
    throw new Error("web/out/_next/static missing — run `npm run build` in new/web before this check");
  }
  const files = fs.readdirSync(outStatic, { recursive: true }).map((entry) => path.join(outStatic, String(entry))).filter((file) => fs.existsSync(file) && fs.statSync(file).isFile());
  let newHits = 0;
  let oldHits = 0;
  for (const file of files) {
    if (!/\.(js|txt)$/.test(file)) continue;
    const text = fs.readFileSync(file, "utf8");
    if (text.includes("不参与本地端口冲突校验")) newHits += 1;
    if (text.includes(OLD_PHRASE)) oldHits += 1;
  }
  assert(newHits >= 1, `new sentence not found in built output (hits=${newHits})`);
  assert(oldHits === 0, `old wording still present in built output (hits=${oldHits})`);
});

const failed = results.filter((item) => !item.ok);
const output = {
  suite: "fe1-f01-copy",
  focus: "WP-FE-1 F-01 low: PORT_CONFLICT guidance accuracy (targetPort not part of local port conflict checks)",
  node: process.version,
  typescript: ts.version,
  generatedAt: new Date().toISOString(),
  total: results.length,
  passed: results.length - failed.length,
  failed: failed.length,
  oldGuidance: "端口冲突：代理端口、隧道端口与目标端口需互不相同，且不能与管理端口或其他实例的端口冲突。",
  newGuidance: guidance,
  newGuidanceExpected: expectedNewGuidance,
  fullPortConflictOutput: portConflictOutput,
  results,
};
console.log(JSON.stringify(output, null, 2));
process.exit(failed.length === 0 ? 0 : 1);