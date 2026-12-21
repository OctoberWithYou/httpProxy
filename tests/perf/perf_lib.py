"""Performance reference baseline library for TC-K01 (R-137, P2).

Implements the four scenarios of docs/test-plan.md section 8.11 against the real release
binaries (httpx-server + httpx-client + shared MockTarget), writing report.json,
report.md and raw latency CSV samples.  Numeric reference targets are recorded as
reference-only (not gating); functional correctness (100% success, no 5xx/connection
errors, no crash/OOM, byte-exact payloads) is gating for this script's exit code.

Connection model: one new TLS connection to proxyPort per measured request (Python
stdlib client, matching architecture K-14: the client forwarder uses an independent
target connection per request).  All results are loopback / same-host monotonic clocks.
"""
from __future__ import annotations

import csv
import ctypes
import hashlib
import json
import math
import os
import platform
import random
import secrets
import socket
import sys
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[0]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import harness  # noqa: E402
import http_raw  # noqa: E402
from config import load_config  # noqa: E402
from mock_target import MockTarget  # noqa: E402

ONE_KIB_PATH = "/bytes?n=1024&seed=7"
WARMUP_PATH = ONE_KIB_PATH
UPLOAD_PATH = "/hash"
DOWNLOAD_PATH = "/bytes?n=8388608&seed=456"
SSE_PATH = "/sse?events=30&gapMs=100&id=perf-baseline"


class PerfUnavailable(RuntimeError):
    """Release binaries required for the baseline are not built."""


def utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def percentile(values: list[float], p: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    k = max(0, min(len(ordered) - 1, int(math.ceil(p / 100.0 * len(ordered))) - 1))
    return round(float(ordered[k]), 3)


def summarize_latencies(values: list[float]) -> dict:
    return {
        "count": len(values),
        "minMs": round(min(values), 3) if values else None,
        "p50Ms": percentile(values, 50),
        "p95Ms": percentile(values, 95),
        "p99Ms": percentile(values, 99),
        "maxMs": round(max(values), 3) if values else None,
        "meanMs": round(sum(values) / len(values), 3) if values else None,
    }


def os_working_set(pid: int) -> int | None:
    if os.name != "nt":
        return None
    try:
        import ctypes.wintypes as wt

        class PMC(ctypes.Structure):
            _fields_ = [
                ("cb", wt.DWORD), ("PageFaultCount", wt.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
            ]

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        k32.OpenProcess.restype = wt.HANDLE
        k32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
        handle = k32.OpenProcess(0x0400 | 0x0010, False, int(pid))
        if not handle:
            return None
        try:
            counters = PMC()
            counters.cb = ctypes.sizeof(counters)
            psapi.GetProcessMemoryInfo.argtypes = [wt.HANDLE, ctypes.POINTER(PMC), wt.DWORD]
            if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
                return None
            return int(counters.WorkingSetSize)
        finally:
            k32.CloseHandle(handle)
    except Exception:
        return None


def _write_csv(path: Path, fieldnames: list[str], rows: list[dict]) -> None:
    with open(path, "w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=fieldnames)
        writer.writeheader()
        for row in rows:
            writer.writerow(row)


def _classify_error(exc: BaseException) -> str:
    text = str(exc).lower()
    if "timed out" in text or "timeout" in text:
        return "timeout"
    if "reset" in text or "aborted" in text or "closed" in text or "eof" in text:
        return "connection_reset"
    return "connection_error"


def _get_1kib(proxy_port: int, timeout: float = 15.0):
    started = time.monotonic()
    resp = http_raw.https_request(proxy_port, "GET", ONE_KIB_PATH, timeout=timeout)
    return resp, (time.monotonic() - started) * 1000.0


def _s1_concurrency(proxy_port: int, concurrency: int, seconds: float) -> dict:
    deadline = time.monotonic() + float(seconds)
    started = time.monotonic()

    def worker(_idx: int):
        latencies: list[float] = []
        errors: Counter = Counter()
        non_200 = 0
        five_xx = 0
        first_error: str | None = None
        requests = 0
        while time.monotonic() < deadline:
            requests += 1
            try:
                resp, lat = _get_1kib(proxy_port, timeout=20.0)
                if resp.status == 200 and len(resp.body) == 1024 and resp.body == _expected_1kib():
                    latencies.append(lat)
                else:
                    if resp.status >= 500:
                        five_xx += 1
                        errors["5xx"] += 1
                    else:
                        non_200 += 1
                        errors[f"bad_response_{resp.status}"] += 1
                    if first_error is None:
                        first_error = f"status={resp.status} len={len(resp.body)}"
            except Exception as exc:  # noqa: BLE001
                kind = _classify_error(exc)
                errors[kind] += 1
                if first_error is None:
                    first_error = f"{type(exc).__name__}: {exc}"
        return {"latencies": latencies, "errors": dict(errors), "non200": non_200, "fiveXx": five_xx,
                "firstError": first_error, "requests": requests}

    with ThreadPoolExecutor(max_workers=concurrency) as pool:
        parts = list(pool.map(worker, range(concurrency)))
    duration = time.monotonic() - started
    latencies: list[float] = []
    errors: Counter = Counter()
    first_error = None
    total_requests = 0
    for part in parts:
        latencies.extend(part["latencies"])
        errors.update(part["errors"])
        total_requests += part["requests"]
        if first_error is None and part["firstError"]:
            first_error = part["firstError"]
    errors = {k: int(v) for k, v in errors.items() if v}
    error_count = int(sum(errors.values()))
    success = len(latencies)
    result = {
        "concurrency": concurrency, "durationSeconds": round(duration, 3), "total": total_requests,
        "success": success, "errors": error_count, "errorBreakdown": errors, "fiveXx": int(sum(v for k, v in errors.items() if k == "5xx")),
        "successRate": round(success / total_requests, 6) if total_requests else 0.0,
        "throughputRps": round(success / duration, 2) if duration > 0 else 0.0,
        "firstErrorSample": first_error,
        "latencyMs": summarize_latencies(latencies),
        "_samples": latencies,
    }
    return result


_EXPECTED_1KIB: bytes | None = None


def _expected_1kib() -> bytes:
    global _EXPECTED_1KIB
    if _EXPECTED_1KIB is None:
        _EXPECTED_1KIB = random.Random(7).randbytes(1024)
    return _EXPECTED_1KIB


def _s2_sequential(proxy_port: int, count: int) -> dict:
    latencies: list[float] = []
    errors = 0
    five_xx = 0
    first_error = None
    expected = _expected_1kib()
    for _ in range(count):
        try:
            resp, lat = _get_1kib(proxy_port, timeout=20.0)
            if resp.status == 200 and resp.body == expected:
                latencies.append(lat)
            else:
                errors += 1
                if resp.status >= 500:
                    five_xx += 1
                if first_error is None:
                    first_error = f"status={resp.status} len={len(resp.body)}"
        except Exception as exc:  # noqa: BLE001
            errors += 1
            if first_error is None:
                first_error = f"{type(exc).__name__}: {exc}"
    return {
        "count": count, "success": len(latencies), "errors": errors, "fiveXx": five_xx,
        "successRate": round(len(latencies) / count, 6) if count else 0.0, "firstErrorSample": first_error,
        "latencyMs": summarize_latencies(latencies), "_samples": latencies,
    }


def _s3_large_body(proxy_port: int) -> dict:
    upload = random.Random(123).randbytes(8 * 1024 * 1024)
    upload_sha = hashlib.sha256(upload).hexdigest()
    t0 = time.monotonic()
    up_resp = http_raw.https_request(proxy_port, "POST", UPLOAD_PATH,
                                     headers=[("Content-Type", "application/octet-stream")], body=upload, timeout=120.0)
    upload_elapsed = time.monotonic() - t0
    upload_ok = False
    upload_detail = None
    if up_resp.status == 200:
        try:
            data = up_resp.json()
            upload_ok = data.get("len") == len(upload) and data.get("sha256") == upload_sha
            upload_detail = {"len": data.get("len"), "sha256": data.get("sha256")}
        except Exception as exc:  # noqa: BLE001
            upload_detail = f"invalid JSON: {exc}"
    else:
        upload_detail = f"status {up_resp.status}"

    download = random.Random(456).randbytes(8 * 1024 * 1024)
    download_sha = hashlib.sha256(download).hexdigest()
    t0 = time.monotonic()
    try:
        down_resp = http_raw.https_request(proxy_port, "GET", DOWNLOAD_PATH, timeout=120.0)
        download_elapsed = time.monotonic() - t0
        download_ok = (down_resp.status == 200 and len(down_resp.body) == len(download)
                       and hashlib.sha256(down_resp.body).hexdigest() == download_sha)
        download_detail = {"status": down_resp.status, "len": len(down_resp.body)}
    except Exception as exc:  # noqa: BLE001
        download_elapsed = time.monotonic() - t0
        download_ok = False
        download_detail = f"{type(exc).__name__}: {exc}"
    return {
        "upload": {"verified": upload_ok, "seconds": round(upload_elapsed, 3), "detail": upload_detail,
                   "bytes": len(upload)},
        "download": {"verified": download_ok, "seconds": round(download_elapsed, 3), "detail": download_detail,
                     "bytes": len(download)},
        "totalSeconds": round(upload_elapsed + download_elapsed, 3),
    }


def _s4_sse(proxy_port: int, target: MockTarget, events: int = 30, gap_ms: int = 100) -> dict:
    expected = b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(events))
    sock = http_raw.open_tls_socket("127.0.0.1", proxy_port, timeout=15.0)
    chunks: list[tuple[bytes, int]] = []
    status = None
    try:
        payload = http_raw.build_request_bytes("GET", SSE_PATH, [], None, default_host=f"127.0.0.1:{proxy_port}")
        sock.sendall(payload)
        fp = sock.makefile("rb")
        try:
            status_line = fp.readline(65536)
            parts = status_line.split(b" ", 2)
            status = int(parts[1]) if len(parts) >= 2 and parts[1].isdigit() else None
            headers: dict[str, str] = {}
            while True:
                line = fp.readline(65536)
                if line in (b"\r\n", b"\n", b""):
                    break
                if b":" in line:
                    k, v = line.split(b":", 1)
                    headers[k.decode("latin-1").strip().lower()] = v.decode("latin-1").strip()
            if "chunked" in headers.get("transfer-encoding", "").lower():
                while True:
                    size_line = fp.readline(65536)
                    if not size_line:
                        break
                    size_txt = size_line.split(b";", 1)[0].strip()
                    if not size_txt:
                        continue
                    size = int(size_txt, 16)
                    if size == 0:
                        while True:
                            trailer = fp.readline(65536)
                            if trailer in (b"\r\n", b"\n", b""):
                                break
                        break
                    data = fp.read(size)
                    if len(data) < size:
                        break
                    arrival = time.monotonic_ns()
                    fp.read(2)
                    chunks.append((data, arrival))
            else:
                # Not chunked: read until EOF as one blob (would violate SSE behavior, recorded as such).
                rest = fp.read()
                chunks.append((rest, time.monotonic_ns()))
        finally:
            fp.close()
    finally:
        sock.close()
    body = b"".join(data for data, _ in chunks)
    emits = [e for e in target.emits() if e["id"] == "perf-baseline"]
    emits.sort(key=lambda e: int(e["tsNs"]))
    latencies: list[float] = []
    if len(chunks) == events and len(emits) >= events:
        for idx, (_data, arrival) in enumerate(chunks):
            latencies.append(max(0.0, (arrival - int(emits[idx]["tsNs"])) / 1_000_000.0))
    elif chunks and emits:
        # Coalesced chunks: attribute each arrival to the last emit it covers (still useful as upper bound).
        emit_times = [int(e["tsNs"]) for e in emits]
        for _data, arrival in chunks:
            lat = min(abs(arrival - t) for t in emit_times) / 1_000_000.0
            latencies.append(lat)
    return {
        "status": status, "eventsRequested": events, "gapMs": gap_ms,
        "decodedChunks": len(chunks), "expectedBytes": len(expected), "receivedBytes": len(body),
        "bytesExact": body == expected, "targetEmitRecords": len(emits),
        "additionalLatencyMs": summarize_latencies(latencies),
        "_samples": latencies,
    }


def run_baseline(*, out_dir: str | os.PathLike | None = None, run_id: str | None = None,
                 s1_seconds: float = 15.0, s1_concurrency: int = 50, s2_count: int = 200,
                 warmup: int = 100, cfg=None) -> dict:
    """Run S1-S4 and write report.json/report.md/CSV files under ``out_dir``. Returns the report dict."""
    cfg = cfg or load_config(run_id=run_id)
    if not cfg.server_available or not cfg.client_available:
        raise PerfUnavailable(f"release binaries missing: server={cfg.server_bin} present={cfg.server_available}; "
                              f"client={cfg.client_bin} present={cfg.client_available}")
    out = Path(out_dir) if out_dir is not None else (cfg.run_dir / "perf")
    out.mkdir(parents=True, exist_ok=True)
    log_dir = out / "logs"
    log_dir.mkdir(parents=True, exist_ok=True)
    data_dir = out / "server-data"
    if data_dir.exists():
        # Keep a clean dataDir for every run (single-use artifact directory).
        import shutil
        shutil.rmtree(data_dir, ignore_errors=True)

    started_at = utc_now()
    target = MockTarget(name="perf-target").start()
    server = None
    client = None
    rss_samples: list[dict] = []
    try:
        build = harness.build_fingerprint(cfg, run_dir=out)
        admin_port = harness.lease_port()
        server = harness.start_server(data_dir=data_dir, run_dir=log_dir, admin_port=admin_port,
                                      label="perf-server", health_timeout=15.0, cfg=cfg)
        api = server.new_api()
        api.login_ok()
        proxy_port = harness.lease_port()
        tunnel_port = harness.lease_port()
        inst_resp = api.post("/api/instances", json_body={
            "name": f"perf-{secrets.token_hex(3)}", "proxyPort": proxy_port, "tunnelPort": tunnel_port,
            "targetHost": "127.0.0.1", "targetPort": target.port,
        })
        if inst_resp.status != 201:
            raise RuntimeError(f"instance create failed: {inst_resp!r} {inst_resp.text()[:300]}")
        inst = inst_resp.json()
        start_resp = api.post(f"/api/instances/{inst['id']}/start")
        if start_resp.status != 200:
            raise RuntimeError(f"instance start failed: {start_resp!r} {start_resp.text()[:300]}")
        client = harness.start_client(server_port=tunnel_port, token=inst["tunnelToken"], client_id="perf-client",
                                      insecure=True, log_level="info", run_dir=log_dir, label="perf-client", cfg=cfg,
                                      env_token=True)
        ok, _ = harness.poll_until(
            lambda: api.get(f"/api/instances/{inst['id']}").status == 200
            and api.get(f"/api/instances/{inst['id']}").json()["status"]["connectedClients"] == 1,
            timeout=15.0, interval=0.1,
        )
        if not ok:
            raise RuntimeError(f"client did not authenticate for perf run; logs=\n{client.logs_text(4000)}")

        def sample_rss(label: str) -> dict:
            snap = api.snapshot()
            row = {
                "label": label, "t": round(time.monotonic(), 3),
                "serverSnapshotRssBytes": snap.get("process", {}).get("rssBytes"),
                "serverWorkingSetBytes": os_working_set(server.pid),
                "clientWorkingSetBytes": os_working_set(client.pid) if client.is_running() else None,
                "threads": snap.get("process", {}).get("threads"),
            }
            rss_samples.append(row)
            return row

        sample_rss("start")
        # Warmup (not measured): sequential 1KiB GETs.
        for i in range(int(warmup)):
            resp = http_raw.https_request(proxy_port, "GET", WARMUP_PATH, timeout=15.0)
            if resp.status != 200 or len(resp.body) != 1024:
                raise RuntimeError(f"warmup request {i} failed: status={resp.status} len={len(resp.body)}")
        sample_rss("after-warmup")

        s1 = _s1_concurrency(proxy_port, int(s1_concurrency), float(s1_seconds))
        sample_rss("after-S1")
        s2 = _s2_sequential(proxy_port, int(s2_count))
        sample_rss("after-S2")
        s3 = _s3_large_body(proxy_port)
        sample_rss("after-S3")
        s4 = _s4_sse(proxy_port, target)
        sample_rss("after-S4")

        server_alive = (server.proc.poll() is None)
        try:
            health_ok = server.health(timeout=3.0).status == 200
        except Exception:
            health_ok = False
        client_alive = client.is_running()
        functional_ok = bool(
            server_alive and health_ok and client_alive
            and s1["errors"] == 0 and s1["success"] > 0 and s1["fiveXx"] == 0
            and s2["errors"] == 0 and s2["success"] == int(s2_count)
            and s3["upload"]["verified"] and s3["download"]["verified"]
            and s4["status"] == 200 and s4["bytesExact"] and s4["decodedChunks"] == s4["eventsRequested"]
        )
        s1_ref = (s1["errors"] == 0 and s1["success"] > 0 and s1["fiveXx"] == 0)
        s2_ref = (s2["errors"] == 0 and s2["success"] == int(s2_count))
        s3_ref = (s3["upload"]["verified"] and s3["download"]["verified"] and s3["totalSeconds"] < 20.0)
        s4_p95 = s4["additionalLatencyMs"]["p95Ms"]
        s4_ref = s4["bytesExact"] and s4["decodedChunks"] == s4["eventsRequested"] and s4_p95 is not None and s4_p95 < 200.0
        reference = {
            "note": "numeric reference targets are recorded, not gating (R-137 P2); see test-plan 8.11",
            "S1": {"successRateMet": s1_ref, "successRate": s1["successRate"]},
            "S2": {"successRateMet": s2_ref, "successRate": s2["successRate"]},
            "S3": {"under20s": s3["totalSeconds"] < 20.0, "totalSeconds": s3["totalSeconds"], "met": s3_ref},
            "S4": {"p95Under200ms": (s4_p95 is not None and s4_p95 < 200.0), "p95Ms": s4_p95, "met": s4_ref},
            "allMet": bool(s1_ref and s2_ref and s3_ref and s4_ref),
        }

        # Raw samples CSV.
        _write_csv(out / "samples-s1.csv", ["index", "latencyMs"],
                   [{"index": i, "latencyMs": round(v, 3)} for i, v in enumerate(s1.pop("_samples"))])
        _write_csv(out / "samples-s2.csv", ["index", "latencyMs"],
                   [{"index": i, "latencyMs": round(v, 3)} for i, v in enumerate(s2.pop("_samples"))])
        _write_csv(out / "samples-s4-sse-additional-latency.csv", ["event", "additionalLatencyMs"],
                   [{"event": i, "additionalLatencyMs": round(v, 3)} for i, v in enumerate(s4.pop("_samples"))])
        rss_summary = {
            "samples": rss_samples,
            "serverSnapshotRssStart": rss_samples[0]["serverSnapshotRssBytes"],
            "serverSnapshotRssPeak": max((r["serverSnapshotRssBytes"] or 0) for r in rss_samples),
            "serverSnapshotRssEnd": rss_samples[-1]["serverSnapshotRssBytes"],
            "serverWorkingSetStart": rss_samples[0]["serverWorkingSetBytes"],
            "serverWorkingSetPeak": max((r["serverWorkingSetBytes"] or 0) for r in rss_samples),
            "serverWorkingSetEnd": rss_samples[-1]["serverWorkingSetBytes"],
            "clientWorkingSetStart": rss_samples[0]["clientWorkingSetBytes"],
            "clientWorkingSetPeak": max((r["clientWorkingSetBytes"] or 0) for r in rss_samples),
            "clientWorkingSetEnd": rss_samples[-1]["clientWorkingSetBytes"],
        }
        report = {
            "kind": "perf-baseline",
            "tc": "TC-K01",
            "requirements": ["R-137"],
            "runId": cfg.run_id,
            "startedAt": started_at,
            "finishedAt": utc_now(),
            "environment": harness.collect_env_info(cfg),
            "build": build,
            "parameters": {
                "s1Concurrency": int(s1_concurrency), "s1Seconds": float(s1_seconds), "s2Count": int(s2_count),
                "warmupRequests": int(warmup), "loopback": True,
                "connectionModel": "new TLS connection to proxyPort per request (Python stdlib client)",
                "compressionLevel": 12, "heartbeatIntervalSeconds": 30, "logLevel": "info",
                "target": "shared tests/fixtures/mock_target.py (1KiB /bytes, 8MiB /hash + /bytes, /sse 30x100ms)",
            },
            "scenarios": {"S1": s1, "S2": s2, "S3": s3, "S4": s4},
            "rss": rss_summary,
            "functionalOk": functional_ok,
            "reference": reference,
            "rawSamples": {"S1": "samples-s1.csv", "S2": "samples-s2.csv", "S4": "samples-s4-sse-additional-latency.csv"},
            "processAlive": {"server": bool(server_alive), "clientAlive": bool(client_alive), "healthOk": bool(health_ok)},
        }
        (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        (out / "report.md").write_text(render_markdown(report), encoding="utf-8")
        return report
    finally:
        # Always clean up child processes/target, even on assertion or runtime failures.
        try:
            if client is not None and client.is_running():
                client.kill_tree()
        except Exception:
            pass
        try:
            if server is not None and server.is_running():
                server.kill_tree()
        except Exception:
            pass
        try:
            target.stop()
        except Exception:
            pass


def render_markdown(report: dict) -> str:
    env = report.get("environment") or {}
    build = report.get("build") or {}
    sc = report["scenarios"]
    rss = report["rss"]
    ref = report["reference"]
    lines = [
        "# httpProxy Rust — 性能参考基线（TC-K01 / R-137，P2）",
        "",
        f"- runId: `{report['runId']}`  startedAt: {report['startedAt']}  finishedAt: {report['finishedAt']}",
        f"- 结论: functionalOk=`{report['functionalOk']}`；参考目标全部达标=`{ref.get('allMet')}`（数值仅参考，不阻断首版验收）",
        f"- 环境: {env.get('platform')}；CPU 逻辑核 {env.get('cpuCount')}；Python {env.get('python')}；Node {env.get('node')}",
        f"- 构建: server sha256=`{(build.get('server') or {}).get('sha256')}`；client sha256=`{(build.get('client') or {}).get('sha256')}`",
        f"- 参数: 并发 {report['parameters']['s1Concurrency']} × {report['parameters']['s1Seconds']}s；顺序 {report['parameters']['s2Count']}；预热 {report['parameters']['warmupRequests']}；"
        f"连接模型 `{report['parameters']['connectionModel']}`",
        "",
        "> 说明：环回同机测量；客户端为 Python stdlib 基准驱动器（每请求新建 TLS 连接），结果用于回归对照与容量趋势，不是生产吞吐承诺。",
        "",
        "| 场景 | 结果 |",
        "|---|---|",
        f"| S1 并发吞吐/延迟 | total={sc['S1']['total']} success={sc['S1']['success']} errors={sc['S1']['errors']} 5xx={sc['S1']['fiveXx']} "
        f"吞吐={sc['S1']['throughputRps']} req/s p50={sc['S1']['latencyMs']['p50Ms']}ms p95={sc['S1']['latencyMs']['p95Ms']}ms p99={sc['S1']['latencyMs']['p99Ms']}ms |",
        f"| S2 顺序延迟 | success={sc['S2']['success']}/{sc['S2']['count']} errors={sc['S2']['errors']} "
        f"p50={sc['S2']['latencyMs']['p50Ms']}ms p95={sc['S2']['latencyMs']['p95Ms']}ms p99={sc['S2']['latencyMs']['p99Ms']}ms |",
        f"| S3 8 MiB 大 Body | 上传+回显 {sc['S3']['upload']['seconds']}s（校验={sc['S3']['upload']['verified']}） 下载 {sc['S3']['download']['seconds']}s（校验={sc['S3']['download']['verified']}） 合计 {sc['S3']['totalSeconds']}s（参考 <20s） |",
        f"| S4 SSE 附加延迟（30 事件×100ms） | status={sc['S4']['status']} chunks={sc['S4']['decodedChunks']}/30 bytesExact={sc['S4']['bytesExact']} "
        f"p50={sc['S4']['additionalLatencyMs']['p50Ms']}ms p95={sc['S4']['additionalLatencyMs']['p95Ms']}ms max={sc['S4']['additionalLatencyMs']['maxMs']}ms（参考 p95 <200ms） |",
        f"| RSS（服务端工作集，OS） | 起点={rss['serverWorkingSetStart']} 峰值={rss['serverWorkingSetPeak']} 终点={rss['serverWorkingSetEnd']} bytes |",
        f"| RSS（客户端工作集，OS） | 起点={rss['clientWorkingSetStart']} 峰值={rss['clientWorkingSetPeak']} 终点={rss['clientWorkingSetEnd']} bytes |",
        "",
        "## 参考项判定",
        "",
        f"- S1: 成功率 {sc['S1']['successRate']} → {'达标' if ref['S1']['successRateMet'] else '未达标（参考项）'}",
        f"- S2: 成功率 {sc['S2']['successRate']} → {'达标' if ref['S2']['successRateMet'] else '未达标（参考项）'}",
        f"- S3: {sc['S3']['totalSeconds']}s → {'达标' if ref['S3']['under20s'] else '未达标（参考项）'}",
        f"- S4: p95={ref['S4']['p95Ms']}ms → {'达标' if ref['S4']['p95Under200ms'] else '未达标（参考项）'}",
        "",
        "原始样本：" + "，".join(f"`{k}`={v}" for k, v in (report.get('rawSamples') or {}).items()),
        "",
        "> 进程存活：" + json.dumps(report.get("processAlive"), ensure_ascii=False),
        "",
    ]
    return "\n".join(lines)
