#!/usr/bin/env python3
"""Java 差分 E2E —— 新旧版本黑盒对照（方案/矩阵/脚本骨架，TSE 维护）。

背景（用户 2026-12-21 新增验收要求，PM 转达）：Rust 版本完成后，需要再跑一轮 E2E 并与
原 Java 版本做对比。原 Java 基线（`origin/`，只读）与 Rust 新版**各自完整 Server+Client**
对接同一类本地目标（`tests/fixtures/mock_target.py`）做黑盒 E2E；**不要求跨版本互通**
（旧 v2 协议与新 HPX3 v3 不兼容是有意差异，R-145 非目标）。本文件是**计划/矩阵/骨架**：
真实容器/JVM/二进制驱动与结果采集由产品二进制就绪后 PM 另派的实跑任务实现并验证；
本文件在离线环境即可运行 `--plan` / `--list-cases` / `--preflight` / `--self-test`。

隔离与清理约定（实跑任务必须遵守）：
  * `origin/` 永远只读：Java 基线先复制到 `%TEMP%/httpx-java-diff-<run>/java-origin/`（不含
    `.git`/`.gradle`/`build`），在临时副本内生成测试 keystore、写配置、构建与运行；
    `GRADLE_USER_HOME` 指向临时目录，Java 进程 cwd 为临时目录；不得在 `origin/` 内运行
    gradle/java/keytool 或写任何文件/产物。实跑前后以 `git status`/`origin_guard.py` 核对。
  * Rust 新版使用 `new/` 的 release 二进制与独立的 `dataDir`（`tests/artifacts/<run>/` 下）；
    临时目录与进程在 `finally` 中清理（仅调试 `--keep` 例外并提示手工清理路径）。
  * 矩阵结果分级（三选一 + 环境态）：
      CONSISTENT             两边在比较维度上一致（或均满足同一声明期望）
      INTENTIONAL_DIFFERENCE 差异属于预先声明的有意差异码（原因见 ALLOWED_DIFFERENCES），
                             且 Rust 满足本用例的 rust_expect（新契约）
      REGRESSION             Rust 未满足 rust_expect，或出现未列入允许差异的偏差
      NOT_RUN / BLOCKED(ENV) 未执行/环境缺失 —— 不计通过；最终验收要求零 REGRESSION、
                             零 NOT_RUN/BLOCKED（由 PM 另派的实跑任务产出证据）
  * 新增管理前端/登录封禁/配置热加载/指标历史/审计页面等旧版不存在的功能只作说明
    （INFO_ONLY），不作为回归；多客户端/断连重连在 JD-MULTI 中按有意改进对比。

CLI::
    python tests/acceptance/java_diff_e2e.py --plan [--json-out PATH]
    python tests/acceptance/java_diff_e2e.py --list-cases [--json]
    python tests/acceptance/java_diff_e2e.py --preflight
    python tests/acceptance/java_diff_e2e.py --self-test
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

_COMMON = Path(__file__).resolve().parent.parent / "common"
if str(_COMMON) not in sys.path:
    sys.path.insert(0, str(_COMMON))

import config as config_mod  # noqa: E402

SCHEMA = "httpx.java-diff-matrix.v1"
REQUIREMENT_ID = "R-161"
# 矩阵修订标识（SE t106 裁定 / PM 批准方案 A，2026-12-21）：仅修正 echo 三例的 oracle 比较口径；
# 不新增允许差异码、不改 evaluate_case、不改 R-161/JD-03/JD-05、不改 requirements/wbs。
MATRIX_REVISION = "r161-echo-oracle-plan-a-20261221"
ORACLE_RULING_REL = "docs/reviews/java-diff-echo-oracle-se-ruling.md"
ORACLE_RULING_TASK = "t106"
ORACLE_RULING_SHA256 = "8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc"
JD_ITEMS = ("JD-01", "JD-02", "JD-03", "JD-04", "JD-05")
AC_ITEMS = ("AC-161.1", "AC-161.2", "AC-161.3")
MATRIX_ID = "R-161 / JD-01…JD-05 · Java 差分 E2E（45 例：JD-M/P/S/H/B/SSE/CONC/ERR/MULTI；不占用 R-01…R-160 编号）"
REPORT_REL = "docs/reports/java-diff-e2e-report.md"
EVIDENCE_ARCHIVE_REL = "docs/reviews/evidence/java-diff/<run-id>/"
EVIDENCE_WORKING_REL = "tests/artifacts/<run-id>/java-diff/"
FINAL_GATE_WORDING = (
    "最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、"
    "无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；"
    "没有可运行 Rust 产品前不得宣布完成）"
)

# 每个矩阵组 → R-161 验收子项（requirements §9.1）与 AC 映射；JD-01 隔离、JD-03 分级、
# JD-04 报告/证据、JD-05 最终门禁为运行级/全局约束（见 JD_COVERAGE 与报告模板）。
CATEGORY_JD_AC: dict[str, tuple[tuple[str, ...], tuple[str, ...]]] = {
    "methods": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "path": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "status": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "headers": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "bodies": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "sse": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "concurrency": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "target-errors": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
    "multi-client": (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")),
}

# new-only 增强（旧版不存在，不进入黑盒对比、不得误报为回归）；与 8 个可观察差异码共同构成
# requirements §9.1 JD-03 的批准集（候选：仅当实测差异真实存在且 Rust 满足合约时使用）。
NEW_ONLY_ENHANCEMENTS: dict[str, str] = {
    "NEW_ADMIN_UI": "新增管理前端（Next.js 总览/实例/配置/指标/日志/审计/封禁页面）与实例管理 API；旧版不存在，只作说明、不作回归",
    "NEW_LOGIN_BAN": "新增公网 HTTPS 登录/会话/CSRF/401/429 与按 IP 递增封禁、bans.json 持久化/热加载；旧版不存在，只作说明、不作回归",
    "NEW_CONFIG_HOT_RELOAD": "新增服务端配置全量可管/热生效与重启语义、实例运行中热字段可改；旧版为文件轮询，不作回归",
    "NEW_METRICS_AUDIT": "新增指标快照/总量/峰值/直方图/SQLite 历史与日志/审计查询/页面；旧版不存在，只作说明、不作回归",
}

JD_COVERAGE: list[dict[str, Any]] = [
    {"jd": "JD-01", "title": "基线与只读隔离", "coveredBy": ["run metadata/hashes（origin HEAD、Java 副本 commit、Rust 二进制/web out SHA-256、环境版本）", "隔离复制/临时目录构建运行/finally 清理/origin 前后 git 校验（origin_guard）"], "ac": ["AC-161.3"]},
    {"jd": "JD-02", "title": "对比维度（至少覆盖）", "coveredBy": ["JD-M 方法", "JD-P 路径/查询/编码", "JD-S 状态码", "JD-H 大小写/重复/hop-by-hop 头", "JD-B 请求/响应体（空体/HEAD/204/404/8MiB/gzip）", "JD-SSE 顺序/时延/结束/中断", "JD-CONC 并发", "JD-ERR 目标错误/超时/中途断开", "JD-MULTI 多客户端/断连重连"], "ac": ["AC-161.1", "AC-161.2"]},
    {"jd": "JD-03", "title": "结果分级与判定", "coveredBy": ["evaluate_case()：CONSISTENT / INTENTIONAL_DIFFERENCE / REGRESSION；NOT_RUN/BLOCKED(ENV) 不计通过", "8 个可观察差异码 + 4 个 new-only 增强码为批准候选集；未列入即 REGRESSION，新增须 SE 评估 + PM 书面记录"], "ac": ["AC-161.2"]},
    {"jd": "JD-04", "title": "产物与逐项对比表", "coveredBy": ["docs/reports/java-diff-e2e-report.md 模板（逐项对比表/元数据哈希/差异解释/证据路径+SHA-256/origin 未改/残余风险）", "证据归档 docs/reviews/evidence/java-diff/<run-id>/ 或 tests/artifacts/<run-id>/java-diff/"], "ac": ["AC-161.1", "AC-161.3"]},
    {"jd": "JD-05", "title": "最终验收强制门禁", "coveredBy": [FINAL_GATE_WORDING], "ac": ["AC-161.2"]},
]

# 预先声明的“有意差异”码：只有这些码覆盖的差异才可能判 INTENTIONAL_DIFFERENCE。
ALLOWED_DIFFERENCES: dict[str, str] = {
    "OLD_ERROR_MAPPING_500": "旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进",
    "OLD_METHOD_REJECTION": "旧 Java 对未知/非白名单方法抛错或无 HTTP 响应；Rust 按 R-68 返回 405，属有意改进",
    "OLD_PATH_DECODING": "旧 Java 用 getRequestURI().getPath() 解码/规范化请求路径；Rust 按 R-67 保留 raw target（%xx、点段、//）保真，属有意改进",
    "OLD_HEADER_POLICY": "旧 Java 固定头过滤列表；Rust 按 R-70/R-71 过滤 Connection 逐项 hop-by-hop 头（X-Remove/Keep-Alive/Upgrade/Proxy-Authenticate 等）并保留端到端头，属有意改进",
    "OLD_SSE_CONTENT_TYPE_CASE": "旧 Java 对 SSE 的 Content-Type 判定大小写敏感；Rust 按 R-75 大小写不敏感并及时流式下发，属有意改进",
    "OLD_SSE_ABORT_SEMANTICS": "旧 Java 对 SSE 中断/取消的传播与收尾语义与 Rust 新契约（R-77/R-78）不同；以 Rust 合约与合理性测试为准，记录为有意差异",
    "NEW_MULTI_CLIENT": "旧 Java 为单隧道单客户端；Rust 支持多客户端连接与分发（R-57/R-62），属有意改进",
    "NEW_DISCONNECT_WAIT": "旧 Java 客户端断连后服务不可用/不自动恢复；Rust 实例不退出、请求 503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64），属有意改进",
}

# 旧版不存在的新功能：只作说明，不参与回归判定（不进入 compare 结果）。
INFO_ONLY: list[dict[str, str]] = [
    {"code": "NEW_ADMIN_UI", "feature": "管理前端（Next.js 总览/实例/配置/指标/日志/审计/封禁页面）与实例管理 API", "disposition": "旧版无管理前端/实例管理；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_LOGIN_BAN", "feature": "公网 HTTPS 管理入口 + 登录/会话 Cookie/CSRF/401/429 提示", "disposition": "旧版无登录；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_LOGIN_BAN", "feature": "按来源 IP 递增封禁、bans.json 原子持久化与监控热加载", "disposition": "旧版仅 ip-whitelist.txt；new-only 增强/新语义，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_CONFIG_HOT_RELOAD", "feature": "服务端 15 可写 + 4 只读配置项、API/前端全量可管及热/重启语义、实例热字段可改", "disposition": "旧版为文件配置；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_ADMIN_UI", "feature": "实例管理 API/Create-Start-Stop-Delete/Restart 自动恢复/令牌轮换", "disposition": "旧版固定单实例进程；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_METRICS_AUDIT", "feature": "指标快照/totals/gaugePeaks/延迟直方图/SQLite 历史趋势", "disposition": "旧版 metrics.log/SQLite 结构不同；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "NEW_METRICS_AUDIT", "feature": "日志/审计查询与页面、脱敏与保留策略", "disposition": "旧版无审计页面；new-only 增强，只作说明、不比较、不作回归（不得误报）"},
    {"code": "", "feature": "多客户端并发分发与断连等待新客户端（R-57/R-62/R-63/R-64）", "disposition": "在 JD-MULTI 中作为有意改进对比（NEW_MULTI_CLIENT/NEW_DISCONNECT_WAIT）；其余细粒度指标不比较、不作回归"},
    {"code": "", "feature": "旧 Java v2 隧道协议互操作/旧配置迁移", "disposition": "明确非目标（R-145）：不同版本不互通；不比较、不作回归；各栈只与自身版本配对"},
]


@dataclass(frozen=True)
class AllowedDiff:
    code: str
    reason: str


@dataclass(frozen=True)
class DiffCase:
    id: str
    category: str
    title: str
    driver: str  # http | sse | http_parallel | target_error | multi_client
    method: str = "GET"
    path: str = "/ok"
    request_headers: tuple[tuple[str, str], ...] = ()
    body_kind: str = ""  # "" | text:<text> | bytes:<n>:<seed>
    compare: tuple[str, ...] = ("status",)
    allowed_differences: tuple[AllowedDiff, ...] = ()
    rust_expect: dict[str, Any] = field(default_factory=dict)
    driver_options: dict[str, Any] = field(default_factory=dict)
    notes: str = ""
    tags: tuple[str, ...] = ()


def _diff(code: str) -> AllowedDiff:
    return AllowedDiff(code=code, reason=ALLOWED_DIFFERENCES[code])


def _http(case_id: str, category: str, title: str, method: str, path: str, *, headers: tuple[tuple[str, str], ...] = (),
          body: str = "", compare: tuple[str, ...] = ("status", "body_sha256", "body_len"),
          expect: dict[str, Any] | None = None, allowed: tuple[str, ...] = (), notes: str = "",
          tags: tuple[str, ...] = (), driver: str = "http", options: dict[str, Any] | None = None) -> DiffCase:
    return DiffCase(
        id=case_id, category=category, title=title, driver=driver, method=method, path=path,
        request_headers=headers, body_kind=body, compare=compare,
        allowed_differences=tuple(_diff(c) for c in allowed), rust_expect=dict(expect or {}),
        driver_options=dict(options or {}), notes=notes, tags=tags,
    )


def build_matrix() -> list[DiffCase]:
    """返回 Java 差分 E2E 对比矩阵（45 例：R-161 / JD-01…JD-05）。真实执行时每个 case 由 driver 产生同构 facts。"""
    cases: list[DiffCase] = []

    # ── JD-M：HTTP 方法（GET/POST/PUT/HEAD/DELETE + 未知方法）──────────────────────────
    cases += [
        _http("JD-M-01", "methods", "GET 正常请求", "GET", "/ok",
              compare=("status", "body_sha256", "body_len", "x_target"), expect={"status": 200, "x_target": "ok", "body_len": 10},
              tags=("method", "smoke")),
        _http("JD-M-02", "methods", "POST 带请求体并回显", "POST", "/echo?case=jd-m-02", body="text:hello-java-diff",
              compare=("status", "echo_method", "echo_body_len", "echo_body_sha256", "target_raw_target", "echo_host_matches_target", "resp_content_type_value"),
              expect={"status": 200, "echo_method": "POST", "echo_body_len": 15, "echo_body_sha256": "779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc", "target_raw_target": "/echo?case=jd-m-02", "echo_host_matches_target": True, "resp_content_type_value": "application/json"},
              tags=("method", "echo-semantic-oracle")),
        _http("JD-M-03", "methods", "PUT 带请求体", "PUT", "/echo?case=jd-m-03", body="text:put-body",
              compare=("status", "echo_method", "echo_body_len", "echo_body_sha256"),
              expect={"status": 200, "echo_method": "PUT", "echo_body_len": 8}, tags=("method",)),
        _http("JD-M-04", "methods", "HEAD 无响应体", "HEAD", "/ok",
              compare=("status", "body_len", "x_target"), expect={"status": 200, "body_len": 0, "x_target": "ok"},
              tags=("method",)),
        _http("JD-M-05", "methods", "DELETE 空体", "DELETE", "/echo?case=jd-m-05",
              compare=("status", "echo_method", "echo_body_len", "echo_body_sha256"),
              expect={"status": 200, "echo_method": "DELETE", "echo_body_len": 0}, allowed=("OLD_METHOD_REJECTION",),
              notes="旧 Java 若不支持 DELETE 而报错/断连，按 OLD_METHOD_REJECTION 记为有意差异；Rust 应 200",
              tags=("method", "intentional")),
        _http("JD-M-06", "methods", "未知/非白名单方法（TRACE）", "TRACE", "/ok",
              compare=("status",), expect={"status": 405}, allowed=("OLD_METHOD_REJECTION",),
              notes="旧 Java 可能抛错/断开（无 HTTP 响应）；Rust 应按 R-68 返回 405（有意差异）", tags=("method", "intentional")),
    ]

    # ── JD-P：路径/查询/编码保真 ───────────────────────────────────────────────────────
    cases += [
        _http("JD-P-01", "path", "普通路径 + 查询串保真", "GET", "/echo/a/b?x=1&y=two",
              compare=("status", "target_raw_target"), expect={"status": 200, "target_raw_target": "/echo/a/b?x=1&y=two"},
              tags=("path",)),
        _http("JD-P-02", "path", "百分号编码斜杠/中文查询", "GET", "/echo/a%2Fb?q=%E4%B8%AD%E6%96%87",
              compare=("status", "target_raw_target"), expect={"status": 200, "target_raw_target": "/echo/a%2Fb?q=%E4%B8%AD%E6%96%87"},
              allowed=("OLD_PATH_DECODING",), tags=("path", "intentional")),
        _http("JD-P-03", "path", "点段与双斜杠不被归一", "GET", "/echo/dot/a/../b//c?empty=",
              compare=("status", "target_raw_target"), expect={"status": 200, "target_raw_target": "/echo/dot/a/../b//c?empty="},
              allowed=("OLD_PATH_DECODING",), tags=("path", "intentional")),
        _http("JD-P-04", "path", "%20 与 + 查询保真", "GET", "/echo/a%20b?q=a+b",
              compare=("status", "target_raw_target"), expect={"status": 200, "target_raw_target": "/echo/a%20b?q=a+b"},
              allowed=("OLD_PATH_DECODING",), tags=("path", "intentional")),
        _http("JD-P-05", "path", "保留编码字符 & = % /", "GET", "/echo?q=%26%3D%25&raw=%2f%2F",
              compare=("status", "target_raw_target"), expect={"status": 200, "target_raw_target": "/echo?q=%26%3D%25&raw=%2f%2F"},
              allowed=("OLD_PATH_DECODING",), tags=("path", "intentional")),
    ]

    # ── JD-S：状态码 ─────────────────────────────────────────────────────────────────
    cases += [
        _http("JD-S-01", "status", "201 Created 自定义体", "GET", "/status/201?body=created&ct=text/plain",
              compare=("status", "body_sha256", "body_len"), expect={"status": 201, "body_len": 7}, tags=("status",)),
        _http("JD-S-02", "status", "204 No Content 无体", "GET", "/204",
              compare=("status", "body_len"), expect={"status": 204, "body_len": 0}, tags=("status",)),
        _http("JD-S-03", "status", "404 未知路由 JSON", "GET", "/definitely-missing",
              compare=("status", "body_sha256", "body_len"), expect={"status": 404}, tags=("status",)),
        _http("JD-S-04", "status", "500 目标状态透传", "GET", "/status/500?body=upstream-boom&ct=text/plain",
              compare=("status", "body_sha256", "body_len"), expect={"status": 500, "body_len": 13}, tags=("status",)),
        _http("JD-S-05", "status", "302 重定向（不自动跟随）", "GET", "/redirect?to=/ok",
              compare=("status", "location", "body_sha256", "body_len"), expect={"status": 302, "location": "/ok", "body_len": 8},
              tags=("status",)),
    ]

    # ── JD-H：普通头 / 重复头 / hop-by-hop / Host ─────────────────────────────────────
    cases += [
        _http("JD-H-01", "headers", "普通请求头到达目标", "GET", "/echo?case=jd-h-01",
              headers=(("X-JD-Test", "alpha"), ("User-Agent", "jd-agent/1.0")),
              compare=("status", "req_x_jd_test", "req_user_agent"), expect={"status": 200, "req_x_jd_test": "alpha"},
              tags=("headers",)),
        _http("JD-H-02", "headers", "重复请求头保持数量与值", "GET", "/echo?case=jd-h-02",
              headers=(("X-Dup", "one"), ("X-Dup", "two")),
              compare=("status", "req_x_dup_values"), expect={"status": 200, "req_x_dup_values": ["one", "two"]},
              tags=("headers", "duplicate")),
        _http("JD-H-03", "headers", "重复响应头 Set-Cookie 保留", "GET", "/cookies",
              compare=("status", "set_cookie_pairs"), expect={"status": 200, "set_cookie_pairs": ["a=1", "b=2"]},
              tags=("headers", "duplicate")),
        _http("JD-H-04", "headers", "hop-by-hop 响应头过滤（/hop）", "GET", "/hop",
              compare=("status", "x_keep", "x_remove_present", "connection_present"),
              expect={"status": 200, "x_keep": "keep", "x_remove_present": False, "connection_present": False},
              allowed=("OLD_HEADER_POLICY",), notes="Rust 应移除 Connection/X-Remove/Keep-Alive/Upgrade/Proxy-Authenticate，保留 X-Keep",
              tags=("headers", "hop", "intentional")),
        _http("JD-H-05", "headers", "Host 由目标侧重建（不转发伪造 Host）", "GET", "/echo?case=jd-h-05",
              headers=(("Host", "evil.example"),), compare=("status", "echo_host_matches_target"),
              expect={"status": 200, "echo_host_matches_target": True}, tags=("headers",)),
        _http("JD-H-06", "headers", "大小写头名/值：X-MiXeD-Case: VaLuE 目标不区分大小写查得同值", "GET", "/echo?case=jd-h-06",
              headers=(("X-MiXeD-Case", "VaLuE"),), compare=("status", "req_x_mixed_case_value"),
              expect={"status": 200, "req_x_mixed_case_value": "VaLuE"}, tags=("headers", "case")),
        _http("JD-H-07", "headers", "响应头名大小写不敏感查询与值保真（X-Resp/Content-Type）", "GET", "/cookies",
              compare=("status", "resp_x_resp_value", "resp_content_type_value"),
              expect={"status": 200, "resp_x_resp_value": "v", "resp_content_type_value": "text/plain"},
              tags=("headers", "case", "response")),
    ]

    # ── JD-B：请求/响应体边界（空体/HEAD/204/404/8MiB/gzip）────────────────────────────
    cases += [
        _http("JD-B-01", "bodies", "空响应体 200", "GET", "/empty200",
              compare=("status", "body_len", "body_sha256"), expect={"status": 200, "body_len": 0}, tags=("body",)),
        _http("JD-B-02", "bodies", "POST 空请求体回显", "POST", "/echo?case=jd-b-03", body="",
              compare=("status", "echo_method", "echo_body_len", "echo_body_sha256", "target_raw_target", "echo_host_matches_target", "resp_content_type_value"),
              expect={"status": 200, "echo_method": "POST", "echo_body_len": 0, "echo_body_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "target_raw_target": "/echo?case=jd-b-03", "echo_host_matches_target": True, "resp_content_type_value": "application/json"},
              tags=("body", "echo-semantic-oracle")),
        _http("JD-B-03", "bodies", "404 自定义文本体", "GET", "/status/404?body=not-found&ct=text/plain",
              compare=("status", "body_len", "body_sha256"), expect={"status": 404, "body_len": 9}, tags=("body",)),
        _http("JD-B-04", "bodies", "8MiB 响应体（确定性 /bytes）", "GET", "/bytes?n=8388608&seed=20261221",
              compare=("status", "body_len", "body_sha256"), expect={"status": 200, "body_len": 8388608},
              options={"read_timeout_s": 180}, tags=("body", "large")),
        _http("JD-B-05", "bodies", "8MiB 请求体回显（POST /echo）", "POST", "/echo?case=jd-b-05", body="bytes:8388608:20261221",
              compare=("status", "echo_method", "echo_body_len", "echo_body_sha256", "target_raw_target", "echo_host_matches_target", "resp_content_type_value"),
              expect={"status": 200, "echo_method": "POST", "echo_body_len": 8388608, "echo_body_sha256": "b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb", "target_raw_target": "/echo?case=jd-b-05", "echo_host_matches_target": True, "resp_content_type_value": "application/json"},
              options={"read_timeout_s": 240}, tags=("body", "large", "echo-semantic-oracle")),
        _http("JD-B-06", "bodies", "gzip 响应保真（Content-Encoding + 原始字节 + 解压后语义等价）", "GET", "/gzip",
              compare=("status", "content_encoding", "body_len", "body_sha256", "decoded_body_sha256"),
              expect={"status": 200, "content_encoding": "gzip"}, options={"read_timeout_s": 60}, tags=("body", "gzip"),
              notes="比较 Content-Encoding、原始 body 字节与解压后语义等价（decoded_body_sha256）；隧道 zstd 为内部实现，黑盒仅记录耗时/大小差异，不参与相等比较"),
        _http("JD-B-07", "bodies", "普通响应体 /ok 完整且仅一份", "GET", "/ok",
              compare=("status", "body_len", "body_sha256"), expect={"status": 200, "body_len": 10}, tags=("body",)),
    ]

    # ── JD-SSE：事件顺序/结束/中断（driver=sse；facts: events, event_count, clean_end, interrupted…）──
    cases += [
        DiffCase(id="JD-SSE-01", category="sse", title="SSE 5 事件顺序/时延/增量到达与正常结束", driver="sse", method="GET",
                 path="/sse?events=5&gapMs=80&id=jd1", compare=("status", "event_count", "events", "clean_end", "incremental_delivery"),
                 rust_expect={"status": 200, "event_count": 5, "clean_end": True, "incremental_delivery": True},
                 driver_options={"max_events": 5, "total_timeout_s": 30, "record_timestamps_ms": True}, tags=("sse", "latency"),
                 notes="每事件到达时间戳（event_timestamps_ms）记录到证据并只作时延记录/阈值参考；比较事件序列/数量/结束/是否增量到达"),
        DiffCase(id="JD-SSE-02", category="sse", title="Text/Event-Stream 大小写判定（混合大小写）", driver="sse", method="GET",
                 path="/sse/mixedcase?events=3&gapMs=60&id=jd2", compare=("status", "event_count", "events", "clean_end"),
                 allowed_differences=(_diff("OLD_SSE_CONTENT_TYPE_CASE"),),
                 rust_expect={"status": 200, "event_count": 3, "clean_end": True},
                 driver_options={"max_events": 3, "total_timeout_s": 30}, tags=("sse", "intentional")),
        DiffCase(id="JD-SSE-03", category="sse", title="SSE 目标中断（/sse/abort）", driver="sse", method="GET",
                 path="/sse/abort", compare=("events_prefix_len", "interrupted"),
                 allowed_differences=(_diff("OLD_SSE_ABORT_SEMANTICS"),),
                 rust_expect={"interrupted": True, "events_prefix_len": 2},
                 driver_options={"max_events": 8, "total_timeout_s": 30}, tags=("sse", "intentional", "abort")),
        DiffCase(id="JD-SSE-04", category="sse", title="无限 SSE 流式观察 + 客户端主动中断", driver="sse", method="GET",
                 path="/sse/infinite?size=4096&intervalMs=5&id=jd4", compare=("streaming_observed", "at_least_3_events_before_abort"),
                 rust_expect={"streaming_observed": True, "at_least_3_events_before_abort": True},
                 driver_options={"max_events": 3, "total_timeout_s": 30, "client_abort": True}, tags=("sse", "stream")),
        DiffCase(id="JD-SSE-05", category="sse", title="零事件 SSE（立即正常结束）", driver="sse", method="GET",
                 path="/sse?events=0&gapMs=10&id=jd5", compare=("status", "event_count", "events", "clean_end"),
                 rust_expect={"status": 200, "event_count": 0, "clean_end": True},
                 driver_options={"max_events": 0, "total_timeout_s": 30}, tags=("sse",)),
    ]

    # ── JD-CONC：并发连接 ─────────────────────────────────────────────────────────────
    cases += [
        _http("JD-CONC-01", "concurrency", "12 并发 GET /ok", "GET", "/ok",
              compare=("all_status_200", "all_bodies_correct"), expect={"all_status_200": True, "all_bodies_correct": True},
              driver="http_parallel", options={"count": 12, "timeout_s": 60}, tags=("concurrency",)),
        _http("JD-CONC-02", "concurrency", "8 并发不同 /slow 请求", "GET", "/slow?ms=120&id=jd-conc",
              compare=("all_status_200", "distinct_body_count"), expect={"all_status_200": True, "distinct_body_count": 8},
              driver="http_parallel", options={"count": 8, "timeout_s": 60}, tags=("concurrency",)),
    ]

    # ── JD-ERR：目标错误/超时映射（旧 500 空体 → 新 502/504，有意差异）──────────────────
    cases += [
        _http("JD-ERR-01", "target-errors", "目标连接前重置（/close-before-headers）→ 新 502", "GET", "/close-before-headers",
              compare=("status",), expect={"status": 502}, allowed=("OLD_ERROR_MAPPING_500",), driver="target_error",
              options={"variant": "close_before_headers", "timeout_s": 30}, tags=("error-mapping", "intentional")),
        _http("JD-ERR-02", "target-errors", "目标响应畸形（/malformed）→ 新 502", "GET", "/malformed",
              compare=("status",), expect={"status": 502}, allowed=("OLD_ERROR_MAPPING_500",), driver="target_error",
              options={"variant": "malformed_response", "timeout_s": 30}, tags=("error-mapping", "intentional")),
        _http("JD-ERR-03", "target-errors", "目标连接被拒（指向未监听端口）→ 新 502", "GET", "/ok",
              compare=("status",), expect={"status": 502}, allowed=("OLD_ERROR_MAPPING_500",), driver="target_error",
              options={"variant": "connect_refused", "timeout_s": 30}, tags=("error-mapping", "intentional")),
        _http("JD-ERR-04", "target-errors", "目标响应超时（/slow 超过配置超时）→ 新 504", "GET", "/slow?ms=8000&id=jd-timeout",
              compare=("status",), expect={"status": 504}, allowed=("OLD_ERROR_MAPPING_500",), driver="target_error",
              options={"variant": "timeout", "timeout_s": 60, "target_slow_ms": 8000, "rust_target_timeout_ms": 1500},
              tags=("error-mapping", "intentional", "timeout")),
        _http("JD-ERR-05", "target-errors", "目标响应中途断开（/close-mid-body）→ 新按错误映射 502", "GET", "/close-mid-body",
              compare=("status",), expect={"status": 502}, allowed=("OLD_ERROR_MAPPING_500",), driver="target_error",
              options={"variant": "close_mid_body", "timeout_s": 30}, tags=("error-mapping", "intentional", "abort"),
              notes="JD-02 目标响应中途断开；若 Rust 已开始流式下发则以中断传播为准（实跑若与 502 预期不同须按契约/SE 评审，不静默放行）"),
    ]

    # ── JD-MULTI：多客户端/断连重连（新版本有意改进）────────────────────────────────────
    cases += [
        DiffCase(id="JD-MULTI-01", category="multi-client", title="两个客户端同时在线并均可服务", driver="multi_client",
                 compare=("concurrent_two_clients", "requests_ok"),
                 allowed_differences=(_diff("NEW_MULTI_CLIENT"),),
                 rust_expect={"concurrent_two_clients": True, "requests_ok": True},
                 driver_options={"scenario": "two_clients"}, tags=("multi-client", "intentional")),
        DiffCase(id="JD-MULTI-02", category="multi-client", title="全部客户端断开 → 503 等待 → 新客户端接入恢复", driver="multi_client",
                 compare=("after_disconnect_status", "reconnect_recovers"),
                 allowed_differences=(_diff("NEW_DISCONNECT_WAIT"),),
                 rust_expect={"after_disconnect_status": 503, "reconnect_recovers": True},
                 driver_options={"scenario": "disconnect_all_then_reconnect", "reconnect_timeout_s": 20},
                 tags=("multi-client", "reconnect", "intentional")),
        DiffCase(id="JD-MULTI-03", category="multi-client", title="杀掉活动客户端后新客户端接管并恢复服务", driver="multi_client",
                 compare=("reconnect_recovers", "proxy_recovers"),
                 allowed_differences=(_diff("NEW_DISCONNECT_WAIT"),),
                 rust_expect={"reconnect_recovers": True, "proxy_recovers": True},
                 driver_options={"scenario": "kill_active_client_reconnect", "reconnect_timeout_s": 20},
                 tags=("multi-client", "reconnect", "intentional")),
    ]
    return cases


CASES: list[DiffCase] = build_matrix()


def case_to_dict(case: DiffCase) -> dict[str, Any]:
    d = asdict(case)
    d["allowed_differences"] = [{"code": a.code, "reason": a.reason} for a in case.allowed_differences]
    d["request_headers"] = [list(h) for h in case.request_headers]
    d["compare"] = list(case.compare)
    d["tags"] = list(case.tags)
    jd_refs, ac_refs = CATEGORY_JD_AC.get(case.category, (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")))
    d["requirement"] = REQUIREMENT_ID
    d["jdRefs"] = list(jd_refs)
    d["acRefs"] = list(ac_refs)
    return d


def _expect_matches(expected: Any, actual: Any) -> bool:
    if isinstance(expected, (list, tuple)):
        # List/tuple expectations are exact structured values (e.g. JD-H-02 ["one","two"],
        # JD-H-03 ["a=1","b=2"]), not membership in an alternatives list.
        return isinstance(actual, (list, tuple)) and list(actual) == list(expected)
    return actual == expected


def evaluate_case(case: DiffCase, java_facts: dict[str, Any], rust_facts: dict[str, Any]) -> dict[str, Any]:
    """按矩阵声明判定单个 case：CONSISTENT / INTENTIONAL_DIFFERENCE / REGRESSION。

    java_facts/rust_facts 由实跑 driver 产生（同构 dict）。rust_expect 任一不满足 → REGRESSION
    （即使存在 allowed_differences）；否则比较 compare 维度：全等 → CONSISTENT；有差异且有
    预先声明的 allowed_differences → INTENTIONAL_DIFFERENCE；否则 → REGRESSION。
    """
    jd_refs, ac_refs = CATEGORY_JD_AC.get(case.category, (("JD-01", "JD-02", "JD-03", "JD-04"), ("AC-161.1", "AC-161.2")))
    meta = {"requirement": REQUIREMENT_ID, "jdRefs": list(jd_refs), "acRefs": list(ac_refs)}
    rust_violations = [k for k, v in case.rust_expect.items() if not _expect_matches(v, rust_facts.get(k))]
    missing = [k for k in case.compare if k not in java_facts or k not in rust_facts]
    if rust_violations:
        return {**meta, "id": case.id, "category": case.category, "status": "REGRESSION",
                "reason": "Rust 未满足 rust_expect: " + ", ".join(rust_violations),
                "differences": [], "rust_violations": rust_violations, "missing_facts": missing}
    if missing:
        return {**meta, "id": case.id, "category": case.category, "status": "REGRESSION",
                "reason": "缺少比较事实（driver 未产出）: " + ", ".join(missing),
                "differences": [], "rust_violations": [], "missing_facts": missing}
    diffs = [k for k in case.compare if java_facts.get(k) != rust_facts.get(k)]
    if not diffs:
        return {**meta, "id": case.id, "category": case.category, "status": "CONSISTENT", "reason": "全部比较维度一致",
                "differences": [], "rust_violations": [], "missing_facts": []}
    if case.allowed_differences:
        codes = [a.code for a in case.allowed_differences]
        reasons = [a.reason for a in case.allowed_differences]
        return {**meta, "id": case.id, "category": case.category, "status": "INTENTIONAL_DIFFERENCE",
                "reason": "有意差异 [" + "+".join(codes) + "]: " + "；".join(reasons),
                "differences": diffs, "allowed_difference_codes": codes, "rust_violations": [], "missing_facts": []}
    return {**meta, "id": case.id, "category": case.category, "status": "REGRESSION",
            "reason": "未列入允许差异的偏差: " + ", ".join(diffs),
            "differences": diffs, "rust_violations": [], "missing_facts": []}


def matrix_summary() -> dict[str, Any]:
    categories: dict[str, int] = {}
    drivers: dict[str, int] = {}
    for c in CASES:
        categories[c.category] = categories.get(c.category, 0) + 1
        drivers[c.driver] = drivers.get(c.driver, 0) + 1
    return {"schema": SCHEMA, "requirement": REQUIREMENT_ID, "matrixId": MATRIX_ID, "totalCases": len(CASES),
            "categories": categories, "drivers": drivers,
            "jdItems": list(JD_ITEMS), "acceptanceCriteria": list(AC_ITEMS), "jdCoverage": JD_COVERAGE,
            "allowedDifferenceCodes": sorted(ALLOWED_DIFFERENCES),
            "newOnlyEnhancementCodes": sorted(NEW_ONLY_ENHANCEMENTS), "infoOnlyCount": len(INFO_ONLY)}


def preflight() -> dict[str, Any]:
    """只读探测：Java 工具链、origin 状态与 Rust 二进制是否就绪（不构建、不启动任何进程/容器）。"""
    cfg = config_mod.load_config()
    origin = Path(os.environ.get("HTTPX_ORIGIN_DIR") or (cfg.new_root.parent / "origin"))
    checks: dict[str, Any] = {}
    checks["origin_dir"] = {"path": str(origin), "exists": origin.is_dir()}
    for tool in ("java", "keytool", "gradle"):
        checks[tool] = {"on_path": bool(shutil.which(tool)), "path": shutil.which(tool)}
    checks["JAVA_HOME"] = os.environ.get("JAVA_HOME", "")
    checks["origin_gradlew"] = (origin / "gradlew.bat").is_file() or (origin / "gradlew").is_file()
    checks["rust_server_bin"] = {"path": str(cfg.server_bin), "exists": cfg.server_bin.is_file()}
    checks["rust_client_bin"] = {"path": str(cfg.client_bin), "exists": cfg.client_bin.is_file()}
    checks["mock_target"] = {"path": str(cfg.fixtures_dir / "mock_target.py"), "exists": (cfg.fixtures_dir / "mock_target.py").is_file()}
    java_ok = checks["java"]["on_path"] and checks["keytool"]["on_path"] and (checks["gradle"]["on_path"] or checks["origin_gradlew"])
    rust_present = checks["rust_server_bin"]["exists"] and checks["rust_client_bin"]["exists"]
    checks["java_toolchain_ready"] = java_ok
    checks["rust_binaries_present"] = rust_present
    # stage B: live dual-stack executor is implemented in java_diff_runner.py (--execute).
    # Environment readiness does not assert product equivalence or final R-161 acceptance.
    checks["executor_available"] = True
    checks["execution_ready"] = bool(java_ok and rust_present and checks["mock_target"]["exists"] and checks["origin_dir"]["exists"])
    hints: list[str] = [
        "stage B 已实现 --execute 真实双栈驱动（tests/acceptance/java_diff_runner.py）；--execute 输出 PRELIMINARY/NOT_FINAL，"
        "正式 R-161 结论须由阶段 C 在 WP-11 最终签收构建/最终 RC 上重跑 45 例并出正式报告",
    ]
    if not java_ok:
        hints.append("需要 JDK 17+（java/keytool）及 gradle 或 origin 的 gradlew；Java 基线在只读复制的临时副本内构建")
    if not rust_present:
        hints.append("Rust 二进制不存在（target/release/httpx-server.exe、httpx-client.exe）；实跑须待产品二进制就绪后由 PM 另派")
    else:
        # 文件存在不代表产品实现就绪（可能是 WP-00 桩）；实跑前必须确认版本/自检。
        hints.append("Rust 二进制文件存在，但本骨架不据此认定产品就绪（可能是 WP-00 桩）；实跑任务须先确认产品实现并启用驱动")
    if not checks["origin_dir"]["exists"]:
        hints.append("origin 目录不存在（应用 HTTPX_ORIGIN_DIR 指向只读 Java 基线）")
    return {"schema": SCHEMA, "checkedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "checks": checks, "ready": checks["execution_ready"], "hints": hints}
def _sha256_file(path: Path) -> str | None:
    try:
        return __import__("hashlib").sha256(path.read_bytes()).hexdigest()
    except OSError:
        return None


def _cmd_first_line(cmd: list[str], timeout: float = 10.0) -> str | None:
    """只读执行版本探测命令（java -version / node --version 等，不写文件/不访问 origin）。"""
    try:
        cp = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL)  # noqa: S603
        out = ((cp.stdout or "") + "\n" + (cp.stderr or "")).strip()
        return out.splitlines()[0].strip() if out else None
    except Exception:
        return None


def _git_readonly(origin: Path, *args: str) -> str | None:
    try:
        cp = subprocess.run(["git", "-C", str(origin), *args], capture_output=True, text=True, timeout=10, stdin=subprocess.DEVNULL)  # noqa: S603
        return cp.stdout.strip() if cp.returncode == 0 else None
    except Exception:
        return None


def collect_run_metadata(run_id: str) -> dict[str, Any]:
    """收集报告 JD-04/JD-01 所需的只读元数据与哈希（不构建/不启动/不写任何文件）。

    实际执行时由实跑任务在 Java 临时副本内记录 javaCopy.commit（git rev-parse HEAD）与
    Gradle/Java/Rust/Node 版本；本函数已可离线采集 origin HEAD/status/diff、Rust 二进制
    SHA-256、web/out 聚合哈希与环境版本（java/node/npm/OS/Python）。
    """
    cfg = config_mod.load_config(run_id=run_id)
    origin = Path(os.environ.get("HTTPX_ORIGIN_DIR") or (cfg.new_root.parent / "origin"))
    head = _git_readonly(origin, "rev-parse", "HEAD")
    status = _git_readonly(origin, "status", "--porcelain")
    diff = _git_readonly(origin, "diff", "--stat")
    wrapper = origin / "gradle" / "wrapper" / "gradle-wrapper.properties"
    wrapper_url = None
    if wrapper.is_file():
        for line in wrapper.read_text(encoding="utf-8", errors="replace").splitlines():
            if line.startswith("distributionUrl="):
                wrapper_url = line.split("=", 1)[1].strip()
                break
    out = cfg.new_root / "web" / "out"
    out_files = sorted(p for p in out.rglob("*") if p.is_file()) if out.is_dir() else []
    manifest_lines: list[str] = []
    out_bytes = 0
    for p in out_files:
        b = p.read_bytes()
        out_bytes += len(b)
        manifest_lines.append(f"{__import__('hashlib').sha256(b).hexdigest()}  {len(b):>8}  {p.relative_to(out).as_posix()}")
    out_agg = __import__("hashlib").sha256(("\n".join(manifest_lines) + "\n").encode("utf-8")).hexdigest() if out_files else None
    return {
        "schema": "httpx.java-diff-run-metadata.v1", "runId": run_id,
        "collectedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "requirement": REQUIREMENT_ID,
        "origin": {"path": str(origin), "head": head, "statusClean": status == "", "statusPorcelain": status, "diffClean": diff == "", "diffStat": diff},
        "javaCopy": {"commit": None, "note": "实跑任务复制 origin 后在临时副本内执行 git rev-parse HEAD 并填入（只读复制，不写 origin）"},
        "rustBinaries": {
            "server": {"path": str(cfg.server_bin), "exists": cfg.server_bin.is_file(), "sha256": _sha256_file(cfg.server_bin)},
            "client": {"path": str(cfg.client_bin), "exists": cfg.client_bin.is_file(), "sha256": _sha256_file(cfg.client_bin)},
            "note": "文件存在不表示产品实现就绪（可能为 WP-00 桩）；实跑任务须确认产品可运行并记录版本/哈希",
        },
        "webOut": {"path": str(out), "exists": out.is_dir(), "fileCount": len(out_files), "totalBytes": out_bytes, "aggregateSha256": out_agg},
        "environment": {
            "os": platform.platform(), "python": platform.python_version(),
            "java": _cmd_first_line(["java", "-version"]), "JAVA_HOME": os.environ.get("JAVA_HOME", ""),
            "node": _cmd_first_line(["node", "--version"]), "npm": _cmd_first_line(["npm", "--version"], 15.0),
            "gradleWrapperDistributionUrl": wrapper_url, "gradleBin": shutil.which("gradle"),
            "note": "实跑任务补齐实际使用的 Gradle/Rust(cargo) 版本与 Java 副本 commit",
        },
        "reportPath": REPORT_REL, "evidenceArchive": EVIDENCE_ARCHIVE_REL, "evidenceWorking": EVIDENCE_WORKING_REL,
        "originGuardNote": "AC-161.3：执行前后记录 git status --porcelain / git diff --stat / HEAD 并与本元数据一起归档到报告",
    }


def build_plan(run_id: str) -> dict[str, Any]:
    cfg = config_mod.load_config(run_id=run_id)
    summary = matrix_summary()
    return {
        "schema": SCHEMA, "kind": "java-diff-plan", "requirement": REQUIREMENT_ID, "generatedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "runId": run_id, "mode": "plan/dry-run/list/preflight/self-test + stage-B live executor (--execute; PRELIMINARY/NOT_FINAL unless stage C final RC)",
        "matrixRevision": MATRIX_REVISION,
        "oracleRuling": {"task": ORACLE_RULING_TASK, "date": "2026-12-21", "path": ORACLE_RULING_REL, "sha256": ORACLE_RULING_SHA256, "decision": "Plan A: only JD-M-02/JD-B-02/JD-B-05 remove raw echo body_sha256 from compare; stable semantic facts remain; ALLOWED_DIFFERENCES stays 8; evaluate_case unchanged"},
        "summary": summary,
        "r161": {
            "requirement": REQUIREMENT_ID, "jdItems": list(JD_ITEMS), "acceptanceCriteria": list(AC_ITEMS),
            "authority": "docs/requirements.md v1.1 §9.1（R-161/JD-01…JD-05/AC-161.1–AC-161.3）",
            "wbs": "docs/wbs-wave2.md v1.2 · WP-TSE-JAVADIFF",
            "scopeNote": "R-161 为唯一新增验收补充 R；R-01…R-160 编号/语义与 §7 主矩阵/TC/主责统计不变（matrix_rows=160、first_release_rows=144、137 TC、owners 29/70/61）。注意：requirements v1.1 已含 R-161（3 AC），未改动的 check_matrix.py 当前输出 requirements=161/first_release=145/P0=63/ac_total=487（COVERAGE: OK）；selftest.py::test_check_matrix 旧断言 acTotal=484 因此当前失败 1 项（487 != 484），t46 inScope 未含该文件，已报 PM/SE 另派小修更新期望。JD-* 用例映射 R-161 + JD-01…JD-05 + AC-161.1–AC-161.3。",
            "jdCoverage": JD_COVERAGE,
        },
        "isolation": [
            "origin/ 只读：不写入/不运行构建；先复制到 %TEMP%/httpx-java-diff-<run>/java-origin（排除 .git/.gradle/build）",
            "Java：临时副本内由 keytool 生成测试 keystore.jks（alias httpProxyCert/storepass changeit），写空 ip-whitelist.txt 与显式 compression-level.txt；GRADLE_USER_HOME 指向临时目录；gradle --no-daemon 构建/运行；cwd=临时副本",
            "Java 栈：java -jar <temp>/build/libs/<jar> server <httpsPort> <tcpPort> + client 127.0.0.1:<tcpPort> http 127.0.0.1:<targetPort>（Server 启动时等待首个隧道连接，先起 server 再起 client，轮询 HTTPS 就绪）",
            "Rust 栈：httpx-server（独立 dataDir/动态 adminPort）经管理 API 创建并启动实例（targetHost=127.0.0.1/targetPort=<MockTarget>），httpx-client 连接实例 tunnelPort；不跨版本互通（v2 vs v3 有意不兼容，R-145）",
            "目标：tests/fixtures/mock_target.py（同一夹具/路由；每例前 target.reset() 或各栈独立同配置 MockTarget）",
            "清理：finally 终止 Java/Rust 子进程树、关闭 MockTarget、删除临时副本/缓存/keystore；--keep 仅调试并打印手工清理路径；origin 前后 git status/diff + origin_guard 核验",
        ],
        "executionPhases": [
            "0 预检：java/keytool/gradle（或 gradlew）、Rust httpx-server/httpx-client、MockTarget、origin git 干净；缺失 → 全例 NOT_RUN/BLOCKED(ENV)、exit 2（不得记 PASS）",
            "1 复制 origin 到临时工作目录并记录清单/哈希；origin 保持只读",
            "2 临时副本内 keytool 生成测试 keystore + 写测试配置；gradle --no-daemon --no-build-cache 构建 jar（日志入 evidence）",
            "3 启动共享 MockTarget 与 Java 栈（server+client），等待 HTTPS 入口就绪",
            "4 启动 Rust 栈（start_server + AdminApi 登录/创建/启动实例 + start_client），等待 connectedClients>=1",
            "5 逐例执行①同一 HTTP/HTTPS 入口请求形态（origin-form，TLS 到代理入口）经各自栈到同一类目标；按 driver 采集 facts（http/sse/http_parallel/target_error/multi_client）；每例前 reset 目标/清理临时状态；保存每例 java/rust 原始响应摘要到 evidence",
            "6 用本文件 evaluate_case() 分级并生成 java-diff-results.json / java-diff-report.md（逐项：一致/有意差异/回归 + 原因 + 证据路径）",
            "7 清理 Java/Rust 进程、MockTarget、临时副本/keystore/缓存；核对 origin 未变；输出 exit 0/1/2（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；1=存在 REGRESSION；2=BLOCKED/NOT_RUN）",
        ],
        "finalGate": FINAL_GATE_WORDING,
        "gate": FINAL_GATE_WORDING,
        "notRunPolicy": "NOT_RUN/BLOCKED(ENV) 永不计 PASS；Java 基线自身无法构建/启动须记为 BLOCKED(ENV) 并报 PM/SE，不得以 Rust 结果代替差分结论",
        "expectedExitCodes": {"0": "全部 CONSISTENT 或 INTENTIONAL_DIFFERENCE（Rust 均满足 rust_expect）", "1": "任一 REGRESSION", "2": "BLOCKED(ENV)/NOT_RUN（含 Rust 二进制未就绪）"},
        "preflight": preflight(),
        "infoOnly": INFO_ONLY,
        "allowedDifferences": [
            {"code": k, "reason": v, "use": "候选：仅当实测差异真实存在、附设计依据(R/K/§)+证据且 Rust 满足合约时记 INTENTIONAL_DIFFERENCE；实测一致则记 CONSISTENT；未列入且未获书面认可一律 REGRESSION"}
            for k, v in ALLOWED_DIFFERENCES.items()
        ],
        "newOnlyEnhancements": [{"code": k, "reason": v, "disposition": "new-only 增强：只作说明、不作回归、不得误报"} for k, v in NEW_ONLY_ENHANCEMENTS.items()],
        "approvedDifferenceSet": sorted(list(ALLOWED_DIFFERENCES) + list(NEW_ONLY_ENHANCEMENTS)),
        "differencePolicy": "8 个可观察差异码 + 4 个 new-only 增强码为 requirements §9.1 JD-03 批准候选集；新增其他有意差异须经 SE 评估 + PM 书面记录并更新矩阵/差异码，执行时不得临时放宽。",
        "metadata": collect_run_metadata(run_id),
        "cases": [case_to_dict(c) for c in CASES],
        "artifactsLayout": {
            "working": EVIDENCE_WORKING_REL,
            "archive": EVIDENCE_ARCHIVE_REL,
            "report": REPORT_REL,
            "reportAlternate": "docs/acceptance-report.md 的独立章节 + 独立附件（须可追溯到本模板/结果 JSON；TSE 定稿以 docs/reports/java-diff-e2e-report.md 为准）",
            "files": ["java-diff-results.json", "plan.json", "transcript.log",
                      "java-build.log", "java-server.log", "java-client.log", "rust-server.log", "rust-client.log",
                      "cases/<JD-id>-java.json", "cases/<JD-id>-rust.json", "origin-before.txt", "origin-after.txt"],
        },
        "note": "本文件保留方案/矩阵与离线契约（v1.5，R-161/JD-01…JD-05）；stage B 新增真实 --execute 驱动（tests/acceptance/java_diff_runner.py），输出明确 PRELIMINARY/NOT_FINAL，不更新最终报告/不代签最终门禁；正式 R-161 结论由阶段 C 在 WP-11 最终签收构建/最终 RC 上重跑 45 例后另行签署。",
    }


def self_test() -> int:
    checks = 0

    def check(name: str, cond: bool, detail: Any = None) -> None:
        nonlocal checks
        checks += 1
        if not cond:
            raise AssertionError(f"{name}: {detail!r}")

    ids = [c.id for c in CASES]
    check("unique ids", len(ids) == len(set(ids)), ids)
    check("case count == 45", len(CASES) == 45, len(CASES))
    required_categories = {"methods", "path", "status", "headers", "bodies", "sse", "concurrency", "target-errors", "multi-client"}
    cats = {c.category for c in CASES}
    check("all required categories present", required_categories <= cats, required_categories - cats)
    for c in CASES:
        check(f"{c.id} compare non-empty", bool(c.compare))
        check(f"{c.id} rust_expect non-empty", bool(c.rust_expect))
        for a in c.allowed_differences:
            check(f"{c.id} allowed code known", a.code in ALLOWED_DIFFERENCES, a.code)
        if c.allowed_differences:
            check(f"{c.id} intentional has notes/tags", bool(c.notes or "intentional" in c.tags), c.id)
    check("methods matrix covers GET/POST/PUT/HEAD/DELETE/unknown", {"GET", "POST", "PUT", "HEAD", "DELETE", "TRACE"} <= {c.method for c in CASES if c.category == "methods"})
    check("bodies include 8MiB & gzip", any("8388608" in c.path or "bytes:8388608" in c.body_kind for c in CASES if c.category == "bodies") and any(c.path == "/gzip" for c in CASES))
    check("sse includes mixedcase/abort/infinite", {"/sse/mixedcase", "/sse/abort", "/sse/infinite"} <= {c.path.split("?")[0] for c in CASES if c.category == "sse"})
    check("info-only non-empty", len(INFO_ONLY) >= 5)
    check("v2/v3 interop listed as non-goal", any("R-145" in i["disposition"] for i in INFO_ONLY))
    # R-161 / JD-01…JD-05 / AC-161.1–161.3 映射与 new-only 批准集自检
    check("R-161 requirement id", REQUIREMENT_ID == "R-161" and "R-161" in MATRIX_ID)
    check("all JD items covered", {d["jd"] for d in JD_COVERAGE} == set(JD_ITEMS))
    check("all AC items covered", set(AC_ITEMS) <= {a for d in JD_COVERAGE for a in d["ac"]})
    for c in CASES:
        d = case_to_dict(c)
        check(f"{c.id} R-161 mapped", d["requirement"] == "R-161" and "JD-02" in d["jdRefs"] and "JD-01" in d["jdRefs"] and {"AC-161.1", "AC-161.2"} <= set(d["acRefs"]), d.get("jdRefs"))
    check("headers include case-insensitive name/value", {"JD-H-06", "JD-H-07"} <= {c.id for c in CASES})
    check("bodies gzip includes decoded semantic equivalence", "decoded_body_sha256" in next(c for c in CASES if c.id == "JD-B-06").compare)
    check("sse includes incremental delivery + timestamps option", "incremental_delivery" in next(c for c in CASES if c.id == "JD-SSE-01").compare and next(c for c in CASES if c.id == "JD-SSE-01").driver_options.get("record_timestamps_ms") is True)
    check("target-errors include mid-body disconnect + timeout variants", {"close_before_headers", "malformed_response", "connect_refused", "timeout", "close_mid_body"} <= {c.driver_options.get("variant") for c in CASES if c.category == "target-errors"})
    check("new-only enhancement codes complete", set(NEW_ONLY_ENHANCEMENTS) == {"NEW_ADMIN_UI", "NEW_LOGIN_BAN", "NEW_CONFIG_HOT_RELOAD", "NEW_METRICS_AUDIT"})
    check("info-only carries all four new-only codes", {"NEW_ADMIN_UI", "NEW_LOGIN_BAN", "NEW_CONFIG_HOT_RELOAD", "NEW_METRICS_AUDIT"} <= {i.get("code", "") for i in INFO_ONLY})
    check("approved candidate difference codes = 8 + 4", len(ALLOWED_DIFFERENCES) == 8 and len(NEW_ONLY_ENHANCEMENTS) == 4)
    by_id = {c.id: c for c in CASES}

    # 分类器自检：一致
    c = by_id["JD-M-01"]
    r = evaluate_case(c, {"status": 200, "body_sha256": "abc", "body_len": 10, "x_target": "ok"},
                      {"status": 200, "body_sha256": "abc", "body_len": 10, "x_target": "ok"})
    check("classifier consistent", r["status"] == "CONSISTENT", r)
    # 分类器自检：未允许差异 → REGRESSION
    r = evaluate_case(c, {"status": 200, "body_sha256": "abc", "body_len": 10, "x_target": "ok"},
                      {"status": 200, "body_sha256": "DIFFERENT", "body_len": 10, "x_target": "ok"})
    check("classifier unallowed diff -> regression", r["status"] == "REGRESSION" and "body_sha256" in r["differences"], r)
    # 有意差异：旧 500 vs 新 502，且 Rust 符合 rust_expect
    c = by_id["JD-ERR-01"]
    r = evaluate_case(c, {"status": 500}, {"status": 502})
    check("classifier intentional error mapping", r["status"] == "INTENTIONAL_DIFFERENCE" and r.get("allowed_difference_codes") == ["OLD_ERROR_MAPPING_500"], r)
    # Rust 不满足新契约 → REGRESSION（即使 Java 相同）
    r = evaluate_case(c, {"status": 500}, {"status": 500})
    check("classifier rust expectation failure -> regression", r["status"] == "REGRESSION" and "status" in r["rust_violations"], r)
    # 有意差异但两边一致 → CONSISTENT
    r = evaluate_case(c, {"status": 502}, {"status": 502})
    check("classifier intentional but equal -> consistent", r["status"] == "CONSISTENT", r)
    # 多客户端：旧单客户端 false vs 新 true → INTENTIONAL；Rust 未恢复 → REGRESSION
    c = by_id["JD-MULTI-02"]
    r = evaluate_case(c, {"after_disconnect_status": None, "reconnect_recovers": False},
                      {"after_disconnect_status": 503, "reconnect_recovers": True})
    check("classifier multi-client intentional", r["status"] == "INTENTIONAL_DIFFERENCE" and "NEW_DISCONNECT_WAIT" in r.get("allowed_difference_codes", []), r)
    r = evaluate_case(c, {"after_disconnect_status": None, "reconnect_recovers": False},
                      {"after_disconnect_status": 503, "reconnect_recovers": False})
    check("classifier multi-client rust failure -> regression", r["status"] == "REGRESSION", r)
    # 路径保真：旧解码 vs 新 raw，Rust 满足 raw 期望 → INTENTIONAL
    c = by_id["JD-P-02"]
    r = evaluate_case(c, {"status": 200, "target_raw_target": "/echo/a/b?q=中文"},
                      {"status": 200, "target_raw_target": "/echo/a%2Fb?q=%E4%B8%AD%E6%96%87"})
    check("classifier path decoding intentional", r["status"] == "INTENTIONAL_DIFFERENCE", r)
    # 缺少事实 → REGRESSION（不得静默一致）
    r = evaluate_case(by_id["JD-SSE-01"], {"status": 200}, {"status": 200, "event_count": 5, "events": [], "clean_end": True})
    check("classifier missing facts -> regression", r["status"] == "REGRESSION" and r["missing_facts"], r)
    # ── SE t106 echo oracle 方案 A（2026-12-21）：仅三例稳定语义比较；防放宽/防回归 ──
    ECHO_ORACLE_CASES = {
        "JD-M-02": ("/echo?case=jd-m-02", 15, "779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc"),
        "JD-B-02": ("/echo?case=jd-b-03", 0, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        "JD-B-05": ("/echo?case=jd-b-05", 8388608, "b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb"),
    }
    ECHO_SEMANTIC_COMPARE = ("status", "echo_method", "echo_body_len", "echo_body_sha256", "target_raw_target", "echo_host_matches_target", "resp_content_type_value")
    for cid, (raw_target, blen, bsha) in ECHO_ORACLE_CASES.items():
        c = by_id[cid]
        check(f"{cid} echo oracle compare exact set", tuple(c.compare) == ECHO_SEMANTIC_COMPARE, c.compare)
        check(f"{cid} echo oracle raw body_sha256/body_len not compared", "body_sha256" not in c.compare and "body_len" not in c.compare, c.compare)
        check(f"{cid} echo oracle no client-generated header compare", not ({"req_user_agent", "resp_content_type_value_x"} & set(c.compare)), c.compare)
        for k in ECHO_SEMANTIC_COMPARE:
            check(f"{cid} echo semantic compare includes {k}", k in c.compare, c.compare)
        expected_stable = {"status": 200, "echo_method": "POST", "echo_body_len": blen, "echo_body_sha256": bsha,
                           "target_raw_target": raw_target, "echo_host_matches_target": True, "resp_content_type_value": "application/json"}
        for k, v in expected_stable.items():
            check(f"{cid} echo stable rust_expect {k}", c.rust_expect.get(k) == v, c.rust_expect.get(k))
        check(f"{cid} echo oracle adds no allowed difference", len(c.allowed_differences) == 0, c.allowed_differences)
    DETERMINISTIC_RAW_HASH_CASES = ("JD-M-01", "JD-S-01", "JD-S-03", "JD-S-04", "JD-S-05", "JD-B-01", "JD-B-03", "JD-B-04", "JD-B-06", "JD-B-07")
    raw_hash_ids = tuple(c.id for c in CASES if "body_sha256" in c.compare)
    check("raw body_sha256 compare exactly the 10 deterministic non-echo cases", len(raw_hash_ids) == 10 and set(raw_hash_ids) == set(DETERMINISTIC_RAW_HASH_CASES), raw_hash_ids)
    for cid in DETERMINISTIC_RAW_HASH_CASES:
        check(f"{cid} deterministic raw body_sha256 retained", "body_sha256" in by_id[cid].compare, by_id[cid].compare)
    check("ALLOWED_DIFFERENCES remains 8 (no new code for echo oracle)", len(ALLOWED_DIFFERENCES) == 8, list(ALLOWED_DIFFERENCES))
    check("echo oracle matrix revision + ruling hash recorded", MATRIX_REVISION == "r161-echo-oracle-plan-a-20261221" and ORACLE_RULING_SHA256 == "8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc", MATRIX_REVISION)
    _root = Path(__file__).resolve().parent.parent.parent
    _ruling = _root / ORACLE_RULING_REL
    check("SE t106 ruling file hash matches recorded", _ruling.is_file() and hashlib.sha256(_ruling.read_bytes()).hexdigest() == ORACLE_RULING_SHA256, str(_ruling))
    # 用 t105 保存的原始 facts 离线重评（补充审计；不替代新预跑、不改旧 t105 产物）
    _t105_candidates = [
        _root / "docs/reviews/evidence/java-diff/20261221-1418-t105-java-diff-preliminary/java-diff-results.json",
        _root / "tests/artifacts/20261221-1418-t105-java-diff-preliminary/java-diff/java-diff-results.json",
    ]
    _t105_path = next((q for q in _t105_candidates if q.is_file()), None)
    check("t105 saved facts exist for echo oracle offline re-eval", _t105_path is not None, [str(q) for q in _t105_candidates])
    _t105_doc = json.loads(_t105_path.read_text(encoding="utf-8"))
    _t105_cases = {x["id"]: x for x in _t105_doc["cases"]}
    for cid in ECHO_ORACLE_CASES:
        _saved = _t105_cases[cid]
        jf, rf = _saved["java_facts"], _saved["rust_facts"]
        r = evaluate_case(by_id[cid], jf, rf)
        check(f"{cid} t105 facts offline re-eval -> CONSISTENT (diffs/violations/missing empty)",
              r["status"] == "CONSISTENT" and r["differences"] == [] and r["rust_violations"] == [] and r["missing_facts"] == [], r)
        for field in ("echo_body_sha256", "echo_body_len", "echo_method", "status", "echo_host_matches_target"):
            bad = dict(rf); orig = bad[field]
            bad[field] = (not orig) if isinstance(orig, bool) else (orig + 1 if isinstance(orig, int) else str(orig) + "-TAMPERED")
            rr = evaluate_case(by_id[cid], jf, bad)
            check(f"{cid} tampered Rust {field} -> REGRESSION", rr["status"] == "REGRESSION" and (field in rr.get("rust_violations", []) or field in rr.get("differences", [])), rr)
        jb = dict(jf); jb.pop("echo_body_sha256", None)
        rr = evaluate_case(by_id[cid], jb, rf)
        check(f"{cid} missing Java echo_body_sha256 -> REGRESSION/missing_facts", rr["status"] == "REGRESSION" and "echo_body_sha256" in rr.get("missing_facts", []), rr)
        rb = dict(rf); rb.pop("echo_host_matches_target", None)
        rr = evaluate_case(by_id[cid], jf, rb)
        check(f"{cid} missing Rust echo_host_matches_target -> REGRESSION", rr["status"] == "REGRESSION" and "echo_host_matches_target" in rr.get("rust_violations", []), rr)
    _c = by_id["JD-M-01"]
    _r = evaluate_case(_c, {"status": 200, "body_sha256": "deterministic-raw", "body_len": 10, "x_target": "ok"}, {"status": 200, "body_sha256": "TAMPERED", "body_len": 10, "x_target": "ok"})
    check("non-echo raw body_sha256 tamper (JD-M-01) -> REGRESSION", _r["status"] == "REGRESSION" and "body_sha256" in _r["differences"], _r)
    _c = by_id["JD-B-04"]
    _r = evaluate_case(_c, {"status": 200, "body_len": 8388608, "body_sha256": "deterministic-raw"}, {"status": 200, "body_len": 8388608, "body_sha256": "TAMPERED"})
    check("non-echo raw body_sha256 tamper (JD-B-04) -> REGRESSION", _r["status"] == "REGRESSION" and "body_sha256" in _r["differences"], _r)
    # 计划输出结构与 preflight 只读
    plan = build_plan("selftest-java-diff")
    check("plan total matches", plan["summary"]["totalCases"] == len(CASES), plan["summary"])
    check("plan echo oracle matrix revision/ruling recorded", plan.get("matrixRevision") == MATRIX_REVISION and plan.get("oracleRuling", {}).get("sha256") == ORACLE_RULING_SHA256 and plan.get("oracleRuling", {}).get("task") == "t106", plan.get("oracleRuling"))
    check("plan cases serializable", len(plan["cases"]) == len(CASES) and json.dumps(plan, ensure_ascii=True))
    check("plan gate exact SE wording", plan["gate"] == FINAL_GATE_WORDING and "三签齐全" in plan["gate"] and "无 REGRESSION" in plan["gate"] and "没有可运行 Rust 产品前不得宣布完成" in plan["gate"])
    check("plan r161 block", plan["r161"]["requirement"] == "R-161" and plan["r161"]["jdCoverage"] == JD_COVERAGE)
    check("plan approved difference set 12", len(plan["approvedDifferenceSet"]) == 12 and set(NEW_ONLY_ENHANCEMENTS) <= set(plan["approvedDifferenceSet"]))
    md = plan["metadata"]
    check("metadata origin head/clean", isinstance(md["origin"]["head"], str) and md["origin"]["statusClean"] is True and md["origin"]["diffClean"] is True, md["origin"])
    check("metadata rust binaries sha256 fields", "sha256" in md["rustBinaries"]["server"] and "sha256" in md["rustBinaries"]["client"])
    check("metadata web out aggregate", "aggregateSha256" in md["webOut"] and "fileCount" in md["webOut"])
    check("metadata env versions present", bool(md["environment"].get("java")) and bool(md["environment"].get("node")) and bool(md["environment"].get("python")) and bool(md["environment"].get("os")))
    check("report path points docs/reports", md["reportPath"] == "docs/reports/java-diff-e2e-report.md" and plan["artifactsLayout"]["report"] == REPORT_REL)
    pre = preflight()
    check("preflight read-only shape", "checks" in pre and "ready" in pre and isinstance(pre["ready"], bool))
    print(f"JAVA_DIFF_SKELETON_SELFTEST OK requirement={REQUIREMENT_ID} cases={len(CASES)} checks={checks} categories={len(cats)} "
          f"jd_items={len(JD_ITEMS)} ac_items={len(AC_ITEMS)} info_only={len(INFO_ONLY)} allowed_diffs={len(ALLOWED_DIFFERENCES)} "
          f"new_only={len(NEW_ONLY_ENHANCEMENTS)} preflight_ready={pre['ready']}")
    return 0


def main(argv: list[str] | None = None) -> int:
    cfg = config_mod.load_config()
    parser = argparse.ArgumentParser(description="Java differential E2E plan/matrix + stage-B live dual-stack executor (TSE; --execute is PRELIMINARY unless stage C final RC)")
    parser.add_argument("--plan", "--dry-run", dest="plan", action="store_true", help="print plan + matrix summary (offline; --dry-run alias)")
    parser.add_argument("--list-cases", action="store_true", help="print matrix cases")
    parser.add_argument("--preflight", action="store_true", help="read-only environment readiness probe (exit 0 ready else 2)")
    parser.add_argument("--self-test", action="store_true", help="validate matrix integrity and classifier logic offline")
    parser.add_argument("--execute", action="store_true", help="run real dual-stack Java/Rust differential driver (stage B; output PRELIMINARY/NOT_FINAL; exit 0/1/2 per matrix rules)")
    parser.add_argument("--run-id", default="java-diff-plan")
    parser.add_argument("--json", action="store_true", help="JSON output for --list-cases")
    parser.add_argument("--json-out", default="", help="write --plan JSON to path")
    parser.add_argument("--out-dir", default="", help="--execute output dir (default tests/artifacts/<run-id>/java-diff)")
    parser.add_argument("--rust-server-bin", default=str(cfg.server_bin), help="Rust server binary to pin/copy (default target/release/httpx-server.exe)")
    parser.add_argument("--rust-client-bin", default=str(cfg.client_bin), help="Rust client binary to pin/copy (default target/release/httpx-client.exe)")
    parser.add_argument("--web-out", default=str(cfg.web_out), help="Rust web static export to pin/copy (default new/web/out)")
    parser.add_argument("--java-baseline-dir", default="", help="stage-A baseline dir with http-proxy.jar/keystore.jks/configs (default newest docs/reviews/evidence/java-diff/*/baseline)")
    parser.add_argument("--cases", default="", help="--execute optional comma-separated case IDs (default all 45)")
    parser.add_argument("--categories", default="", help="--execute optional comma-separated categories (default all 9)")
    parser.add_argument("--keep-workdir", action="store_true", help="--execute keep temp java-work/rust-data dirs for manual inspection")
    args = parser.parse_args(argv)
    if args.execute:
        import java_diff_runner
        args.matrix_revision = MATRIX_REVISION
        args.oracle_ruling_task = ORACLE_RULING_TASK
        args.oracle_ruling_path = ORACLE_RULING_REL
        args.oracle_ruling_sha256 = ORACLE_RULING_SHA256
        return java_diff_runner.execute(args, CASES, evaluate_case, matrix_summary, ALLOWED_DIFFERENCES)
    if args.self_test:
        return self_test()
    if args.preflight:
        pre = preflight()
        print(json.dumps(pre, ensure_ascii=True, indent=2))
        return 0 if pre["ready"] else 2
    if args.list_cases:
        if args.json:
            print(json.dumps([case_to_dict(c) for c in CASES], ensure_ascii=True, indent=2))
        else:
            for c in CASES:
                allowed = ",".join(a.code for a in c.allowed_differences) or "-"
                print(f"{c.id:12s} {c.category:14s} {c.driver:12s} {c.method:7s} {c.path[:52]:52s} allowed={allowed}")
        return 0
    # default / --plan
    plan = build_plan(args.run_id)
    if args.json_out:
        path = Path(args.json_out)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(plan, ensure_ascii=True, indent=2) + "\n", encoding="utf-8")
    s = plan["summary"]
    print("== Java 差分 E2E 计划（骨架） ==")
    print(f"schema={SCHEMA} requirement={s['requirement']} matrix={MATRIX_ID} cases={s['totalCases']} infoOnly={s['infoOnlyCount']}")
    print("jdItems=" + ", ".join(s["jdItems"]) + " | acceptanceCriteria=" + ", ".join(s["acceptanceCriteria"]))
    print("categories=" + ", ".join(f"{k}:{v}" for k, v in sorted(s["categories"].items())))
    print("drivers=" + ", ".join(f"{k}:{v}" for k, v in sorted(s["drivers"].items())))
    print("allowedDifferences=" + ", ".join(ALLOWED_DIFFERENCES))
    print("newOnlyEnhancements=" + ", ".join(NEW_ONLY_ENHANCEMENTS))
    md = plan["metadata"]
    print(f"metadata: originHead={md['origin']['head']} originStatusClean={md['origin']['statusClean']} originDiffClean={md['origin']['diffClean']} "
          f"rustServerSha256={md['rustBinaries']['server']['sha256']} rustClientSha256={md['rustBinaries']['client']['sha256']} "
          f"webOutFiles={md['webOut']['fileCount']} webOutBytes={md['webOut']['totalBytes']} webOutAggregate={md['webOut']['aggregateSha256']} javaCopyCommit={md['javaCopy']['commit']}")
    print("report=" + md["reportPath"] + " | evidenceArchive=" + EVIDENCE_ARCHIVE_REL + " | evidenceWorking=" + EVIDENCE_WORKING_REL)
    pf = plan["preflight"]
    print(f"preflight: java_toolchain_ready={pf['checks']['java_toolchain_ready']} "
          f"rust_binaries_present={pf['checks']['rust_binaries_present']} executor_available={pf['checks']['executor_available']} "
          f"execution_ready={pf['ready']}")
    for h in pf["hints"]:
        print("  hint: " + h)
    print("finalGate: " + plan["gate"])
    print("note: " + plan["note"])
    if args.json_out:
        print("wrote " + args.json_out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
