#!/usr/bin/env python
"""qa-proxy coverage mapping checker (test-plan matrix -> delivered test classes).

Parses docs/test-plan.md section 7 rows owned by qa-proxy, then AST-scans
tests/e2e/proxy, tests/e2e/restart and tests/perf for test classes carrying TC_ID /
REQUIREMENTS and real assertions.  Exits 0 only when every owned TC is mapped to at
least one non-placeholder test class that covers all R rows assigned to that TC.
Usage:
    python tests/e2e/proxy/check_coverage.py
    python tests/e2e/proxy/check_coverage.py --write-coverage tests/e2e/proxy/COVERAGE.md
"""
from __future__ import annotations

import argparse
import ast
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]          # new/
PLAN = ROOT / "docs" / "test-plan.md"
DIRS = [ROOT / "tests" / "e2e" / "proxy", ROOT / "tests" / "e2e" / "restart", ROOT / "tests" / "perf"]
COLLABORATION_EXTRAS = {"TC-K01": ["R-137"], "TC-K03": ["R-139"], "TC-K07": ["R-115"]}
TC_RE = re.compile(r"TC-[A-Z]\d+")


def parse_plan() -> tuple[dict[str, dict], list[dict]]:
    text = PLAN.read_text(encoding="utf-8").splitlines()
    start = next(i for i, l in enumerate(text) if l.startswith("## 7."))
    end = next(i for i, l in enumerate(text) if i > start and l.startswith("## 8."))
    owned: dict[str, dict] = {}
    rows: list[dict] = []
    for line in text[start:end]:
        if not line.startswith("| R-"):
            continue
        cols = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cols) < 6:
            continue
        rid, priority, tc_text, points, owner, auto = cols[:6]
        m = TC_RE.search(tc_text)
        if not m:
            continue
        tc = m.group(0)
        row = {"requirement": rid, "priority": priority, "tc": tc, "title": tc_text.replace(tc, "").strip(),
               "owner": owner, "auto": auto, "points": points}
        rows.append(row)
        if owner.startswith("qa-proxy"):
            info = owned.setdefault(tc, {"requirements": [], "priorities": [], "title": row["title"]})
            info["requirements"].append(rid)
            info["priorities"].append(priority)
            if row["title"]:
                info["title"] = row["title"]
    return owned, rows


def literal_str(node, default=""):
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    return default


def literal_seq(node) -> list[str]:
    if isinstance(node, (ast.Tuple, ast.List)):
        out = []
        for elt in node.elts:
            if isinstance(elt, ast.Constant) and isinstance(elt.value, str):
                out.append(elt.value)
        return out
    return []


def scan_tests() -> dict[str, list[dict]]:
    found: dict[str, list[dict]] = defaultdict(list)
    for directory in DIRS:
        for path in sorted(directory.glob("test_*.py")):
            tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
            for cls in [n for n in ast.walk(tree) if isinstance(n, ast.ClassDef)]:
                tc = None
                reqs: list[str] = []
                for stmt in cls.body:
                    if isinstance(stmt, ast.Assign):
                        for target in stmt.targets:
                            if isinstance(target, ast.Name) and target.id == "TC_ID":
                                tc = literal_str(stmt.value, "") or None
                            if isinstance(target, ast.Name) and target.id == "REQUIREMENTS":
                                reqs = literal_seq(stmt.value)
                if not tc:
                    continue
                methods = []
                class_asserts = 0
                for fn in [n for n in cls.body if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef))]:
                    if not fn.name.startswith("test_"):
                        continue
                    statements = [s for s in fn.body if not (isinstance(s, ast.Expr) and isinstance(s.value, ast.Constant))]
                    asserts = 0
                    for node in ast.walk(fn):
                        if isinstance(node, ast.Assert):
                            asserts += 1
                        elif isinstance(node, ast.Call):
                            func = node.func
                            name = func.attr if isinstance(func, ast.Attribute) else (func.id if isinstance(func, ast.Name) else "")
                            if name.startswith("assert") or name in ("fail", "skipTest"):
                                asserts += 1
                            if isinstance(func, ast.Attribute) and func.attr in ("wait_totals", "assert_proxy_error",
                                                                                  "assert_forbidden_403", "assert_totals_delta"):
                                pass
                    class_asserts += asserts
                    methods.append({"name": fn.name, "statements": len(statements), "asserts": asserts})
                has_tag = False
                for dec in cls.decorator_list:
                    target = dec.func if isinstance(dec, ast.Call) else dec
                    if isinstance(target, ast.Attribute) and target.attr == "tag":
                        has_tag = True
                    if isinstance(target, ast.Name) and target.id == "tag":
                        has_tag = True
                found[tc].append({
                    "file": path.relative_to(ROOT).as_posix(), "class": cls.name, "requirements": reqs,
                    "methods": methods, "asserts": class_asserts, "tagged": has_tag,
                    "line": cls.lineno,
                })
    return found


def evaluate(owned: dict, found: dict) -> tuple[list[str], list[str]]:
    errors: list[str] = []
    warnings: list[str] = []
    for tc, info in sorted(owned.items(), key=lambda kv: (kv[0][3], int(kv[0][4:]))):
        classes = found.get(tc, [])
        if not classes:
            errors.append(f"{tc}: not mapped to any test class (matrix R={info['requirements']})")
            continue
        covered_reqs = set()
        for cls in classes:
            covered_reqs.update(cls["requirements"])
            if not cls["tagged"]:
                errors.append(f"{tc}: {cls['class']} ({cls['file']}) is missing @runner.tag(...) decorator")
            if not cls["methods"]:
                errors.append(f"{tc}: {cls['class']} has no test_* method")
            for m in cls["methods"]:
                if m["statements"] < 2:
                    errors.append(f"{tc}: {cls['class']}.{m['name']} looks like an empty/placeholder test")
            if cls["asserts"] == 0:
                errors.append(f"{tc}: {cls['class']} has no assertion call (placeholder)")
        missing_reqs = [r for r in info["requirements"] if r not in covered_reqs]
        if missing_reqs:
            errors.append(f"{tc}: REQUIREMENTS missing matrix rows {missing_reqs}; classes={classes}")
    for tc, reqs in COLLABORATION_EXTRAS.items():
        classes = found.get(tc, [])
        if not classes:
            errors.append(f"{tc}: collaboration probes for {reqs} not mapped")
            continue
        covered = {r for cls in classes for r in cls["requirements"]}
        for r in reqs:
            if r not in covered:
                errors.append(f"{tc}: collaboration class REQUIREMENTS must include {r}")
    unknown = sorted(set(found) - set(owned) - set(COLLABORATION_EXTRAS))
    for tc in unknown:
        warnings.append(f"{tc}: delivered as collaboration/extra (not owned by qa-proxy in matrix)")
    return errors, warnings


def render_markdown(owned: dict, found: dict, rows: list[dict]) -> str:
    total_tests = sum(len(c["methods"]) for classes in found.values() for c in classes)
    lines = [
        "# qa-proxy 覆盖映射（TC → 需求 → 自动化落点）",
        "",
        "由 `python tests/e2e/proxy/check_coverage.py --write-coverage tests/e2e/proxy/COVERAGE.md` 生成。",
        "数据源：`docs/test-plan.md` §7 验收矩阵中主责为 `qa-proxy` 的行（55 个 TC / 61 行，含 6 个边界 R），",
        "外加本 WP 协作的协议/数据面安全与性能探针（TC-K03、TC-K07、TC-K01）。",
        "",
        f"- 覆盖 TC：{len(found)} 个（自有 {len(owned)} + 协作 {len(COLLABORATION_EXTRAS)}）；测试方法：{total_tests} 个",
        "- 运行入口：`python tests/common/runner.py --tags proxy,tunnel,instance,metrics,resilience,security,boundary,perf --run-id <id>`；或分目录 `python -m unittest discover -s tests/e2e/proxy -p \"test_*.py\" -v`、`-s tests/e2e/restart`、`python tests/perf/run_baseline.py --report tests/perf/baseline-report.md`",
        "- 断言纪律：每个用例使用独立 dataDir/动态端口/MockTarget 或脚本化原始源；轮询 `poll_until/wait_*` 而非固定 sleep（仅 AC 明确要求的等待/对齐窗口除外）；不修改 `tests/common`、`tests/fixtures` 或生产代码。",
        "",
        "## 1. 矩阵自有 TC（docs/test-plan.md §7 owner=qa-proxy）",
        "",
        "| TC | 矩阵需求（级别） | 测试类（文件） | 测试方法 |",
        "|---|---|---|---|",
    ]
    def order(tc: str):
        return (tc[3], int(re.sub(r"\D", "", tc) or 0))
    for tc in sorted(owned, key=order):
        info = owned[tc]
        req_txt = ", ".join(f"{r} ({p})" for r, p in zip(info["requirements"], info["priorities"]))
        classes = found.get(tc, [])
        cls_txt = "<br>".join(f"`{c['class']}` ({Path(c['file']).name}:{c['line']})" for c in classes)
        methods = "<br>".join(f"`{m['name']}`" for c in classes for m in c["methods"])
        lines.append(f"| {tc} | {req_txt} | {cls_txt} | {methods} |")
    lines += [
        "",
        "## 2. 协作探针与性能（主责 TSE，qa-proxy 提供数据面/协议/性能执行）",
        "",
        "| TC | 需求 | 测试类（文件） | 测试方法 |",
        "|---|---|---|---|",
    ]
    for tc in sorted(COLLABORATION_EXTRAS, key=order):
        classes = found.get(tc, [])
        cls_txt = "<br>".join(f"`{c['class']}` ({Path(c['file']).name}:{c['line']})" for c in classes)
        methods = "<br>".join(f"`{m['name']}`" for c in classes for m in c["methods"])
        lines.append(f"| {tc} | {', '.join(COLLABORATION_EXTRAS[tc])} | {cls_txt} | {methods} |")
    lines += [
        "",
        "## 3. 文件布局与覆盖重点",
        "",
        "| 文件 | 覆盖 TC / 场景 |",
        "|---|---|",
        "| `tests/e2e/proxy/test_c_runtime_lifecycle.py` | C06 启动就绪不等客户端/幂等；C07 启动失败原子性+审计；C08 在途宽限/端口释放/客户端恢复；C11 端口互斥/复用/adminPort 冲突；C12 三实例隔离；C15 管理入口优先/恢复不阻塞；C16 并发 start/stop/delete 串行化 |",
        "| `tests/e2e/proxy/test_d_cli_tls.py` | D01 无界面 CLI/参数/退出码 4/环境令牌优先/PE CUI 子系统；D02 隧道 TLS（未信任退出 3、--tls-ca、主机名不匹配、--insecure 告警、TLS1.2/1.3、无 mTLS）；D13 trace 日志脱敏/无监听端口/慢请求不阻塞+心跳 |",
        "| `tests/e2e/proxy/test_d_tunnel_auth.py` | C17 令牌-实例绑定/轮换仅影响本实例；D03 SERVER_AUTH_OK 字段/错令牌/空令牌/他实例令牌/未认证业务帧/退出码 2；D04 注册计数+client-id 日志+重复 id；D05 目标仅服务端配置/重连后新目标/无 target 参数；D14 rotate/PATCH 自定义令牌/非法 422/审计无明文/旧隧道驱逐 |",
        "| `tests/e2e/proxy/test_d_multiplex.py` | D06 单隧道 30 并发乱序 + 10 普通+2 SSE 无错配/不重发；D07 zstd 级别 1/12/22、连接级协商、PATCH 连接保持、在途 SSE 完整、首事件 ≤1s、压缩率与 level/window 指标 |",
        "| `tests/e2e/proxy/test_d_heartbeat_reconnect.py` | D08 心跳空闲/半开链路 ≤4s×3 轮；D09 退避 1,2,4 时间戳、自动重连、stop/start 存活、Ctrl+Break 退出 0、退出码矩阵、结构化日志；D10 两客户端均衡分发/故障转移/并发非幂等唯一；D11 强杀后仍 running+503+离线 10s+日志；D12 三轮新客户端恢复/旧客户端自动恢复 |",
        "| `tests/e2e/proxy/test_e_http_semantics.py` | E01 仅 HTTPS/无 Cookie/明文静默/TLS 版本/管理入口封禁不影响代理；E02 raw target 保真/绝对 URI/Host 注入不改变目标/无多目标字段；E03 七方法/CONNECT TRACE BREW 405+Allow；E04 1 MiB 二进制/chunked/空体/缓冲后转发/requestBytes；E05 请求头过滤与保真；E06 状态/Location/重复 Set-Cookie/hop-by-hop/HEAD/gzip+不新增 Accept-Encoding；E07 256 KiB 二进制/204/304/空 200/br/deflate |",
        "| `tests/e2e/proxy/test_e_limits_sse.py` | E08 8 MiB 上传/下载+RSS；E09 413 边界 1024/1025/chunked+台账；E10 SSE 首包 ≤1s/字节保真/混合大小写/长流不被 504/富事件跨块 UTF-8；E11 SSE 下游断开取消目标/目标 RST/强杀客户端/正常计数；E12 慢消费者 5s+内存有界+恢复；E13 并发 50 混合；E14 并发上限 503/SSE 占槽/实例隔离；E15 无客户端 503 台账；E16 派发后断连 502 不重派/SSE 终止/另一客户端在途成功 |",
        "| `tests/e2e/proxy/test_e_target_errors.py` | E17 目标不可达 502/503 透传/响应头超时 504（5000→300 重连耗时窗口）/黑洞连接（TCP 超时 504、仅即时 OS 错误 502）/响应头后长流/头前 RST 与畸形/mid-body 不伪装成功；E18 白名单 CIDR/注释/IPv6/热生效 ≤2s/作用域/blocked 指标=0 请求；E19 自签 HTTPS 目标 502→insecure 热 PATCH 重连 ≤2.2s 200+SSE/https 对明文端口 1000ms 与默认 10000ms 均 502 BAD_GATEWAY；E20 六类代理错误信封无内部信息/头超时热 PATCH 等重连后 0.25–2.0s 504/目标自定义 500 原样/403 纯文本例外 |",
        "| `tests/e2e/proxy/test_e_hot_field_reconnect.py` | SE t123 请求级热字段断连重连回归：E09 maxRequestBodyBytes 1024→4096→1024（双客户端重连、3000B 成功、1025B/3000B→413）；E17 targetResponseHeaderTimeoutMs 5000→300（重连后 0.25–2.0s 504）与 targetConnectTimeoutMs 10000→300（重连 + AUTH_OK 探针前后值 10000→300）；负向：D07 仅 compressionLevel（在途 SSE 完整）/heartbeatIntervalSeconds/no-op PATCH 不强制断连且新连接取新值，E18 仅 name/ipWhitelist/maxConcurrentRequests 不强制断连；token 修改/rotate 仍断连并记 rotate 审计由 TC-D14 既有方法覆盖 |",
        "| `tests/e2e/proxy/test_g_metrics_snapshot.py` | G01 两实例全局=实例和/instanceId 过滤/tunnel 最新实例级别；G02 快照全字段类型与零值/非法 UUID 422/不存在 404/未登录 401/禁用启用还原不补记 |",
        "| `tests/e2e/proxy/test_g_metrics_ledger.py` | G03 六条台账逐条（成功 GET/白名单/413/503 透传由 E17/无客户端/SSE）；G04 延迟/大小/SSE 时长分桶；G05 正常/在途/中断 SSE 指标与序列；G06 隧道 opens/closes/帧类型/字节/心跳/错令牌不计/level-window；G07 路径规范化/方法 OTHER/排序/前周期沿用/maxPaths maxIps overflow/storeTop；G08 errors 分类与总和一致/客户端被杀 |",
        "| `tests/e2e/proxy/test_g_metrics_reconcile.py` | G09 AC-111 单周期台账：快照 totals 精确增量+ips/paths+tunnel 帧+SQLite SUM(delta) 对账与卫生检查；G10 P2 速率约 5 req/s/序列 ≤60/静默衰减/重启归零而 trends 与 SQLite 历史保留 |",
        "| `tests/e2e/proxy/test_k03_protocol_probes.py` | K03（协作）预认证畸形/超大 length/旧 HPX2/空 hello、10s 未完整 hello 超时、认证后未知 type/保留 flags/零长 SSE_CHUNK/长度不符/长度炸弹/超长 ABORT、代理口畸形 HTTP → 4xx 或关闭且服务不崩溃 |",
        "| `tests/e2e/proxy/test_k07_proxy_secrets.py` | K07（协作）trace 级别代理流量 AUTH/COOKIE/BODY/QUERY 标记不进入日志 API/日志文件/审计/指标/配置/数据目录/客户端日志/代理错误；令牌仅允许在 instances.json |",
        "| `tests/e2e/proxy/test_k_lo_boundaries.py` | K08 无速率限制/配额/熔断/自动重试/缓存/响应压缩改写/WAF 的配置与行为；L01 Upgrade/WebSocket 不升级 101 双向隧道 |",
        "| `tests/e2e/restart/test_c13_restart_recovery.py` | C13 场景 1：running+客户端自动重连、stopped 不启动、desiredState/config 一致；场景 2：端口被占恢复失败保持 desiredState=running+lastError，管理入口/B 正常，释放后手动 start；场景 3：手动 stop 后重启不自动启动 |",
        "| `tests/perf/test_k01_perf_baseline.py` + `tests/perf/run_baseline.py` / `perf_lib.py` / `baseline.mjs` | K01（协作、P2 参考）S1 50 并发×15s、S2 顺序 200、S3 8 MiB 上传+下载、S4 SSE 30×100ms 附加延迟；report.json/md + CSV；仅功能正确性阻断，数值参考项记录 |",
        "",
        "## 4. 环境条件项与契约边界说明（不作为默认失败）",
        "",
        "- R-84 `受信任证书目标（系统信任测试 CA，条件项）→ 默认即成功`：测试环境不安装测试根 CA 到 Windows 系统信任库，默认路径以自签 HTTPS 目标 502 + `targetTlsInsecure=true` 热生效覆盖；SNI/主机名校验在无法注入系统信任根时只做不匹配即失败的间接验证，已在 TC-E19 说明。",
        "- R-82 `targetConnectTimeoutMs=200 + 黑洞地址`：按契约接受 504（超时）或 OS 立即报错下的 502 并记录实际结果（TC-E17）。",
        "- R-111 `target.responseBytes` 在 SSE 行（行 3）未被 AC-111.1 表格显式列出：TC-G09 对 `target.responseBytes` 增量接受 120（仅普通响应）或 150（含 SSE 事件字节），其余所有列出的 totals/ips/paths/tunnel/SQLite 字段精确断言；如需固定口径由 SE/ TSE 在契约中确认。",
        "- 心跳半开/停止宽限等时间断言带实现/调度容差（4.4s、4.0s 等）；所有等待优先轮询，固定 sleep 仅用于 AC 明确要求的静默窗口（离线 10s、慢消费者 5s、R-111 对齐到 10s 周期）。",
        "- 这些测试资产为「先行编写」：当前阶段只验证 Python 编译通过与 unittest/runner 发现；真实执行与缺陷复测由 PM 另建的 WP-QA-PROXY 验证任务在联调后完成。",
        "",
    ]
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="qa-proxy TC coverage mapping checker")
    parser.add_argument("--write-coverage", default="", help="write COVERAGE.md to this path")
    args = parser.parse_args(argv)
    if not PLAN.is_file():
        print(f"ERROR: test-plan not found: {PLAN}", file=sys.stderr)
        return 1
    owned, rows = parse_plan()
    found = scan_tests()
    errors, warnings = evaluate(owned, found)
    for w in warnings:
        print(f"WARN: {w}")
    for e in errors:
        print(f"ERROR: {e}")
    total_tests = sum(len(c["methods"]) for classes in found.values() for c in classes)
    owned_rows = sum(len(v["requirements"]) for v in owned.values())
    print(f"qa-proxy coverage: owned TCs={len(owned)} (matrix rows={owned_rows}) classes={sum(len(v) for v in found.values())} "
          f"test methods={total_tests} collaboration={sorted(COLLABORATION_EXTRAS)}")
    print(f"missing TCs={len([e for e in errors if 'not mapped' in e])} errors={len(errors)}")
    if args.write_coverage:
        target = Path(args.write_coverage)
        if not target.is_absolute():
            target = ROOT / target
        target.write_text(render_markdown(owned, found, rows), encoding="utf-8")
        print(f"coverage markdown written: {target}")
    if errors:
        print("COVERAGE: FAIL")
        return 1
    print("COVERAGE: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
