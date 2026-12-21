"""Metrics reconciliation helpers for AC-101 / AC-111 end-to-end checks.

The snapshot format follows ``docs/api-contract.md`` section 4.8.  The oracle
does not guess values: callers supply the expected ledger from test-plan
section 8.7 (``AC111_LEDGER`` is a ready-made, documented copy).
"""
from __future__ import annotations

import sqlite3
import time
from collections import Counter
from pathlib import Path
from typing import Any, Callable

from harness import WaitTimeout, quiesce as _harness_quiesce
from http_raw import AdminApi

# AC-111.1 hard expectations (totals deltas relative to the baseline snapshot).
# "derived" holds additional fields fixed by architecture 10.1 / api-contract 4.8.
AC111_LEDGER: list[dict] = [
    {
        "step": 1, "action": "GET /a (200, 100-byte body, target /a)",
        "totals": {
            "http.requests": 1, "requests.completed": 1, "requests.failed": 0, "http.blocked": 0,
            "http.requestBytes": 0, "http.responseBytes": 100, "target.requests": 1, "target.responseBytes": 100,
        },
        "methods": {"GET": 1}, "statusClasses": {"2xx": 1}, "targetStatusClasses": {"2xx": 1},
        "ips": {"127.0.0.1": {"requests": 1, "blocked": 0, "requestBytes": 0, "responseBytes": 100}},
        "paths": {"/a": {"requests": 1, "requestBytes": 0, "responseBytes": 100}},
    },
    {
        "step": 2, "action": "POST /b (request 50 bytes, 200, response 20 bytes, target /b)",
        "totals": {
            "http.requests": 1, "requests.completed": 1, "http.requestBytes": 50, "http.responseBytes": 20,
            "target.requests": 1, "target.requestBytes": 50, "target.responseBytes": 20,
        },
        "methods": {"POST": 1}, "statusClasses": {"2xx": 1}, "targetStatusClasses": {"2xx": 1},
        "ips": {"127.0.0.1": {"requests": 1, "requestBytes": 50, "responseBytes": 20}},
        "paths": {"/b": {"requests": 1, "requestBytes": 50, "responseBytes": 20}},
    },
    {
        "step": 3, "action": "GET /sse (text/event-stream, 3 events x 10 bytes = 30 bytes, normal end)",
        "totals": {
            "http.requests": 1, "requests.completed": 1, "requests.failed": 0,
            "sse.streams.started": 1, "sse.streams.completed": 1, "sse.streams.aborted": 0,
            "sse.events": 3, "sse.bytes": 30, "http.responseBytes": 30,
            "target.requests": 1, "target.sseEvents": 3, "target.sseBytes": 30,
        },
        "methods": {"GET": 1}, "statusClasses": {"2xx": 1}, "targetStatusClasses": {"2xx": 1},
        "ips": {"127.0.0.1": {"requests": 1, "responseBytes": 30}},
        "paths": {"/sse": {"requests": 1, "responseBytes": 30}},
    },
    {
        "step": 4, "action": "GET /blocked (rejected by ipWhitelist, target not hit)",
        "totals": {
            "http.requests": 0, "http.blocked": 1, "requests.completed": 0, "requests.failed": 0,
            "target.requests": 0, "http.requestBytes": 0, "http.responseBytes": 0,
        },
        "methods": {}, "statusClasses": {}, "targetStatusClasses": {},
        "ips": {"127.0.0.1": {"requests": 0, "blocked": 1}},
        "paths": {},
    },
    {
        "step": 5, "action": "GET /ok while connectedClients == 0 (then restore client)",
        "totals": {
            "http.requests": 1, "requests.failed": 1, "requests.completed": 0, "http.blocked": 0,
            "statusClasses.5xx": 1, "target.requests": 0, "http.requestBytes": 0, "http.responseBytes": 0,
        },
        "methods": {"GET": 1}, "statusClasses": {"5xx": 1}, "targetStatusClasses": {},
        "ips": {"127.0.0.1": {"requests": 1}}, "paths": {"/ok": {"requests": 1}},
    },
]


def totals(snapshot: dict) -> dict:
    return dict(snapshot.get("totals") or {})


def snapshot(api: AdminApi, instance_id: str | None = None) -> dict:
    return api.snapshot(instance_id)


def quiesce(api: AdminApi, timeout: float = 30.0, interval: float = 0.2) -> dict:
    """Wait until two consecutive aggregation periods show identical totals."""
    return _harness_quiesce(api, timeout=timeout, interval=interval)


def numeric_delta(before: dict, after: dict) -> dict:
    """``after - before`` for every integer/float key in either mapping."""
    out: dict[str, int | float] = {}
    for key in sorted(set(before) | set(after)):
        b = before.get(key, 0)
        a = after.get(key, 0)
        if isinstance(b, bool) or isinstance(a, bool):
            continue
        if isinstance(b, (int, float)) and isinstance(a, (int, float)) and a != b:
            out[key] = a - b
    return out


def demand_delta(before: dict, after: dict, expected: dict) -> list[str]:
    """Return human-readable mismatches between ``after-before`` and ``expected``.

    ``expected`` maps totals keys to exact desired deltas; missing keys default
    to 0, so unexpected changes are reported too.
    """
    actual = numeric_delta(before, after)
    problems: list[str] = []
    for key in sorted(set(actual) | set(expected)):
        want = expected.get(key, 0)
        got = actual.get(key, 0)
        if got != want:
            problems.append(f"{key}: expected delta {want}, got {got}")
    return problems


def wait_for_totals(
    api: AdminApi, predicate: Callable[[dict], bool], *, timeout: float = 15.0, interval: float = 0.2,
    instance_id: str | None = None, what: str = "expected totals",
) -> dict:
    """Poll snapshots until ``predicate(snapshot['totals'])`` is true."""
    deadline = time.monotonic() + timeout
    last: Any = None
    while time.monotonic() < deadline:
        snap = api.snapshot(instance_id)
        last = snap.get("totals")
        if snap.get("enabled") and predicate(last or {}):
            return snap
        time.sleep(interval)
    raise WaitTimeout(what, timeout, last)


def grep_items(items: list[dict], key: str, value: Any) -> dict | None:
    for item in items:
        if item.get(key) == value:
            return item
    return None


def config_override_snapshot(api: AdminApi, metrics_interval_seconds: int = 1) -> dict:
    """Set ``metricsIntervalSeconds`` and return the PATCH response (must be 200)."""
    resp = api.patch("/api/config", json_body={"metricsIntervalSeconds": int(metrics_interval_seconds)})
    if resp.status != 200:
        raise AssertionError(f"PATCH metricsIntervalSeconds failed: {resp!r} {resp.text()[:200]}")
    return resp.json()


# ---------------------------------------------------------------------------
# SQLite helpers (stdlib sqlite3; open read-only while the server writes via WAL)
# ---------------------------------------------------------------------------

def sqlite_connect_ro(db_path: str | Path, timeout: float = 5.0) -> sqlite3.Connection:
    uri = Path(db_path).resolve().as_uri() + "?mode=ro"
    return sqlite3.connect(uri, uri=True, timeout=timeout)


def sqlite_rows(db_path: str | Path, sql: str, params: tuple = ()) -> list[tuple]:
    con = sqlite_connect_ro(db_path)
    try:
        cur = con.execute(sql, params)
        return [tuple(r) for r in cur.fetchall()]
    finally:
        con.close()


def sqlite_scalar(db_path: str | Path, sql: str, params: tuple = ()):
    rows = sqlite_rows(db_path, sql, params)
    return rows[0][0] if rows else None


def sqlite_tables_and_views(db_path: str | Path) -> dict[str, str]:
    rows = sqlite_rows(db_path, "SELECT name, type FROM sqlite_master WHERE type IN ('table','view') ORDER BY name")
    return {name: typ for name, typ in rows}


def sqlite_table_columns(db_path: str | Path, table: str) -> list[str]:
    return [r[1] for r in sqlite_rows(db_path, f"PRAGMA table_info('{table}')")]


def sqlite_sum_delta(db_path: str | Path, name: str, *, since_ts: int | None = None) -> float:
    if since_ts is None:
        rows = sqlite_rows(db_path, "SELECT COALESCE(SUM(value),0) FROM metric_samples WHERE kind='delta' AND name=?", (name,))
    else:
        rows = sqlite_rows(db_path, "SELECT COALESCE(SUM(value),0) FROM metric_samples WHERE kind='delta' AND name=? AND ts>=?", (name, int(since_ts)))
    return float(rows[0][0] or 0) if rows else 0.0


def sqlite_audit(db_path: str | Path) -> dict:
    """Run the AC-108.1 hygiene checks and return raw facts (caller asserts)."""
    facts: dict[str, Any] = {
        "tables": {},
        "kinds": [],
        "forbidden_total_rows": 0,
        "zero_value_rows": 0,
    }
    try:
        t = sqlite_tables_and_views(db_path)
        facts["tables"] = t
        if "metric_samples" in t:
            facts["kinds"] = [r[0] for r in sqlite_rows(db_path, "SELECT DISTINCT kind FROM metric_samples ORDER BY kind")]
            facts["forbidden_total_rows"] = int(sqlite_scalar(db_path, "SELECT COUNT(*) FROM metric_samples WHERE kind='total'") or 0)
            facts["zero_value_rows"] = int(sqlite_scalar(db_path, "SELECT COUNT(*) FROM metric_samples WHERE value=0") or 0)
    except sqlite3.Error as exc:
        facts["error"] = str(exc)
    return facts


def count_by(items: list[dict], key: str) -> dict:
    return dict(Counter(item.get(key) for item in items))
