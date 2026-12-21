"""TSE t93 WP-09 merged-server real-process E2E (evidence-only).

Real httpx-server.exe on a temporary dataDir, HTTPS admin API, seeded expired audit event (id1),
actual login/logout/session/CSRF/bans/audit flows, external bans.json hot-reload edits, failure
ladder boundaries via persisted records, restart id continuation & session invalidation.
"""
import datetime
import http.client
import json
import os
import pathlib
import re
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import time

ROOT = pathlib.Path(r"D:\proxy\new")
EV = ROOT / "docs/reviews/evidence/t93-wp08-wp09"
TMP = EV / "tmp-wp09"
DATA = TMP / "data"
EXE = ROOT / "target/debug/httpx-server.exe"
HELPER = EV / "send_ctrl_c.py"
STATIC = ROOT / "web/out"
CTX = ssl._create_unverified_context()
CHECKS = []
ADMIN = "admin"
PASSWORD = "Liang12123"
COOKIE = "httpx_admin_session"
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass
TS_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")


def check(name, ok, detail=""):
    CHECKS.append({"name": name, "ok": bool(ok), "detail": detail})
    print(("PASS " if ok else "FAIL ") + name + (" :: " + str(detail) if detail else ""), flush=True)
    return bool(ok)


def now_iso(delta_seconds=0):
    return (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=delta_seconds)).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def rand_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p


def req(port, method, path, body=None, cookie=None, csrf=None, source=None, headers=None, timeout=8):
    hdrs = dict(headers or {})
    if cookie:
        hdrs["Cookie"] = cookie
    if csrf:
        hdrs["x-csrf-token"] = csrf
    data = None
    if body is not None:
        data = body if isinstance(body, bytes) else json.dumps(body).encode("utf-8")
        hdrs.setdefault("Content-Type", "application/json")
    kwargs = {"context": CTX, "timeout": timeout}
    if source:
        kwargs["source_address"] = (source, 0)
    conn = http.client.HTTPSConnection("127.0.0.1", port, **kwargs)
    try:
        conn.request(method, path, body=data, headers=hdrs)
        r = conn.getresponse(); raw = r.read(); hl = r.getheaders()
        h = {k.lower(): v for k, v in hl}
        try:
            j = json.loads(raw.decode("utf-8")) if raw else None
        except Exception:
            j = None
        return {"status": r.status, "headers": h, "headers_raw": hl, "body": raw, "json": j, "error": None}
    except Exception as exc:  # noqa: BLE001
        return {"status": None, "headers": {}, "headers_raw": [], "body": b"", "json": None, "error": repr(exc)}
    finally:
        try: conn.close()
        except Exception: pass


def sec_ok(h):
    return h.get("x-content-type-options") == "nosniff" and h.get("x-frame-options") == "DENY" and h.get("referrer-policy") == "no-referrer" and not any(k.startswith("access-control-") for k in h)


def set_cookie(headers_raw):
    vals = [v for k, v in headers_raw if k.lower() == "set-cookie"]
    return vals


def parse_session_cookie(sc):
    first = sc.split(";", 1)[0]
    if "=" not in first:
        return None
    name, val = first.split("=", 1)
    return (name, val)


def login(port, username, password, source="127.0.0.1", headers=None):
    return req(port, "POST", "/api/auth/login", body={"username": username, "password": password}, source=source, headers=headers)


def start_server(port, tag):
    TMP.mkdir(parents=True, exist_ok=True)
    so = open(TMP / f"stdout-{tag}.log", "wb"); se = open(TMP / f"stderr-{tag}.log", "wb")
    args = [str(EXE), "--data-dir", str(DATA), "--admin-bind", "127.0.0.1", "--admin-port", str(port), "--static-dir", str(STATIC)]
    p = subprocess.Popen(args, stdout=so, stderr=se, cwd=str(ROOT), creationflags=subprocess.CREATE_NEW_CONSOLE)
    t0 = time.monotonic()
    while time.monotonic() - t0 < 15:
        if p.poll() is not None:
            break
        r = req(port, "GET", "/api/health", timeout=1.5)
        if r["status"] == 200:
            return p, so, se, round(time.monotonic() - t0, 2)
        time.sleep(0.15)
    return p, so, se, None


def stop_server(p, so, se):
    t0 = time.monotonic()
    h = subprocess.run([sys.executable, str(HELPER), str(p.pid)], capture_output=True, text=True, timeout=10)
    try:
        rc = p.wait(timeout=10)
        timed_out = False
    except subprocess.TimeoutExpired:
        rc = p.poll(); timed_out = True; p.kill(); p.wait()
    for f in (so, se):
        try: f.flush(); f.close()
        except Exception: pass
    return {"rc": rc, "timed_out": timed_out, "elapsed": round(time.monotonic() - t0, 3), "helper_rc": h.returncode, "helper_out": h.stdout.strip()}


def read_jsonl(path):
    out = []
    try:
        for line in pathlib.Path(path).read_text(encoding="utf-8").splitlines():
            if line.strip():
                out.append(json.loads(line))
    except FileNotFoundError:
        pass
    return out


def audit_file():
    return DATA / "audit" / "audit.jsonl"


def audit_events():
    return read_jsonl(audit_file())


def read_text(path):
    try: return pathlib.Path(path).read_text(encoding="utf-8", errors="replace")
    except Exception: return ""


def read_bans():
    return json.loads((DATA / "bans.json").read_text(encoding="utf-8"))


def write_bans_atomic(doc):
    path = DATA / "bans.json"; tmp = DATA / "bans.json.tse-tmp"
    raw = json.dumps(doc, ensure_ascii=False, indent=2) + "\n"
    tmp.write_text(raw, encoding="utf-8")
    os.replace(tmp, path)


def add_ban_record(ip, failed_count, permanent=False, banned_until=None):
    doc = read_bans()
    recs = [r for r in doc.get("records", []) if r.get("ip") != ip]
    recs.append({"ip": ip, "failedCount": failed_count, "permanent": permanent, "bannedUntil": banned_until, "updatedAt": now_iso(-1)})
    doc = {"version": 1, "updatedAt": now_iso(), "records": recs}
    write_bans_atomic(doc)


def audit_tail_count(action=None, result=None, since_id=0):
    ev = audit_events()
    return [e for e in ev if e["id"] > since_id and (action is None or e.get("action") == action) and (result is None or e.get("result") == result)]


def wait_audit(pred, timeout=4.0, since_id=0):
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        if pred(audit_tail_count(since_id=since_id)):
            return True
        time.sleep(0.08)
    return False


def main():
    if not EXE.exists(): raise SystemExit("missing exe")
    if TMP.exists(): shutil.rmtree(TMP)
    (DATA / "audit").mkdir(parents=True)
    # Seed expired audit id1 (100 days old; default auditRetentionDays=90) for WP-09 F-01.
    old_ts = now_iso(-100 * 24 * 3600)
    seed = {"id": 1, "ts": old_ts, "actor": "system", "sourceIp": "system", "action": "auth.logout", "target": "auth", "result": "success", "detail": {}}
    audit_file().write_text(json.dumps(seed, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
    port = rand_port()
    print("START port", port, "exe_sha256 should be built exe; seeded audit id1 ts", old_ts, flush=True)
    p1, so1, se1, startup = start_server(port, "run1")
    checks = CHECKS
    summary = {}
    secrets_seen = {"session_ids": [], "csrf": []}
    try:
        check("startup_health_200_public", p1.poll() is None and startup is not None, {"startup_s": startup, "pid": p1.pid, "port": port})
        h = req(port, "GET", "/api/health", headers={"Origin": "https://evil.example"})
        check("health_security_headers_no_cors", h["status"] == 200 and sec_ok(h["headers"]) and not any(k.startswith("access-control-") for k in h["headers"]) and h["json"] == {"status": "ok", "version": "0.1.0"}, {"status": h["status"], "body": h["json"]})
        # ---- F-01: startup cleanup removed old id1 ----
        ev = audit_events()
        check("F01_startup_cleanup_removed_seeded_expired_id1", len(ev) == 0 and audit_file().exists(), {"seed_ts": old_ts, "events_after_startup": ev, "audit_file_exists": audit_file().exists(), "log_head": read_text(TMP / "stdout-run1.log").splitlines()[:9]})
        bans0 = read_bans()
        check("startup_bans_json_canonical_empty", bans0.get("version") == 1 and bans0.get("records") == [] and "updatedAt" in bans0, bans0)
        # ---- Login 1 success ----
        r1 = login(port, ADMIN, PASSWORD)
        scs = set_cookie(r1["headers_raw"])
        sc = scs[0] if scs else ""
        cookie_pair = parse_session_cookie(sc)
        sid = cookie_pair[1] if cookie_pair else ""
        if sid: secrets_seen["session_ids"].append(sid)
        csrf1 = (r1["json"] or {}).get("csrfToken", "")
        if csrf1: secrets_seen["csrf"].append(csrf1)
        cookie1 = f"{COOKIE}={sid}"
        expected_cookie = f"{COOKIE}={sid}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=43200"
        check("login1_200_body_csrf_64hex_expires_no_sessionID", r1["status"] == 200 and (r1["json"] or {}).get("user") == {"username": "admin", "role": "admin"} and re.fullmatch(r"[0-9a-f]{64}", csrf1 or "") is not None and bool(TS_RE.match((r1["json"] or {}).get("expiresAt", ""))) and sid not in r1["body"].decode("utf-8", "replace"), {"status": r1["status"], "body_keys": sorted((r1["json"] or {}).keys()), "csrf_len": len(csrf1), "expiresAt": (r1["json"] or {}).get("expiresAt"), "body_has_session_id": sid in r1["body"].decode("utf-8", "replace")})
        check("login1_set_cookie_exact_attrs", len(scs) == 1 and sc == expected_cookie and re.fullmatch(r"[0-9a-f]{64}", sid or "") is not None, {"set_cookie_count": len(scs), "cookie_attrs_ok": sc == expected_cookie, "sid_len": len(sid), "set_cookie": sc.replace(sid, "<sid>") if sid else sc})
        ev = audit_events()
        e2 = ev[-1] if ev else {}
        check("F01_login1_audit_id2_on_disk_fields", len(ev) == 1 and e2.get("id") == 2 and e2.get("action") == "auth.login.success" and e2.get("result") == "success" and e2.get("actor") == "admin" and e2.get("sourceIp") == "127.0.0.1" and e2.get("target") == "auth" and bool(TS_RE.match(e2.get("ts", ""))) and e2.get("detail") == {"username": "admin"} and "id\":1" not in audit_file().read_text(encoding="utf-8"), {"events": ev})
        # ---- session checks ----
        s_ok = req(port, "GET", "/api/auth/session", cookie=cookie1)
        s_none = req(port, "GET", "/api/auth/session")
        s_forged = req(port, "GET", "/api/auth/session", cookie=f"{COOKIE}=" + "0" * 64)
        check("session_with_cookie_200_matches_login", s_ok["status"] == 200 and (s_ok["json"] or {}).get("authenticated") is True and (s_ok["json"] or {}).get("csrfToken") == csrf1 and (s_ok["json"] or {}).get("expiresAt") == (r1["json"] or {}).get("expiresAt") and sid not in s_ok["body"].decode("utf-8", "replace"), {"status": s_ok["status"], "body_keys": sorted((s_ok["json"] or {}).keys())})
        check("session_no_cookie_and_forged_cookie_401", s_none["status"] == 401 and (s_none["json"] or {}).get("error", {}).get("code") == "UNAUTHENTICATED" and s_forged["status"] == 401 and (s_forged["json"] or {}).get("error", {}).get("code") == "UNAUTHENTICATED", {"no_cookie": [s_none["status"], (s_none["json"] or {}).get("error")], "forged": [s_forged["status"], (s_forged["json"] or {}).get("error")]})
        # ---- protected endpoints ----
        bans_r = req(port, "GET", "/api/bans", cookie=cookie1)
        audit_r = req(port, "GET", "/api/audit?action=auth.login.success&limit=10", cookie=cookie1)
        audit_unauth = req(port, "GET", "/api/audit")
        audit_badq = req(port, "GET", "/api/audit?limit=999", cookie=cookie1)
        check("bans_get_with_cookie_200_view", bans_r["status"] == 200 and isinstance((bans_r["json"] or {}).get("records"), list) and bool(TS_RE.match((bans_r["json"] or {}).get("lastLoadedAt", ""))), {"status": bans_r["status"], "records": (bans_r["json"] or {}).get("records"), "lastLoadedAt": (bans_r["json"] or {}).get("lastLoadedAt")})
        check("audit_get_with_cookie_200_filter_items", audit_r["status"] == 200 and len((audit_r["json"] or {}).get("items", [])) == 1 and (audit_r["json"] or {}).get("items", [{}])[0].get("id") == 2 and "nextCursor" in (audit_r["json"] or {}), {"status": audit_r["status"], "items": [(i.get("id"), i.get("action")) for i in (audit_r["json"] or {}).get("items", [])], "nextCursor": (audit_r["json"] or {}).get("nextCursor")})
        check("protected_endpoints_unauth_401_and_invalid_query_422", audit_unauth["status"] == 401 and audit_unauth["json"]["error"]["code"] == "UNAUTHENTICATED" and audit_badq["status"] == 422 and "error" in (audit_badq["json"] or {}), {"unauth": [audit_unauth["status"], audit_unauth["json"]], "badq": [audit_badq["status"], audit_badq["json"]]})
        # ---- logout CSRF 403 then 204 ----
        lo_no_csrf = req(port, "POST", "/api/auth/logout", cookie=cookie1)
        sess_after_403 = req(port, "GET", "/api/auth/session", cookie=cookie1)
        lo_ok = req(port, "POST", "/api/auth/logout", cookie=cookie1, csrf=csrf1)
        clear_scs = set_cookie(lo_ok["headers_raw"])
        old_after_lo = req(port, "GET", "/api/auth/session", cookie=cookie1)
        ev = audit_events(); e3 = ev[-1] if ev else {}
        check("logout_no_csrf_403_session_still_valid", lo_no_csrf["status"] == 403 and (lo_no_csrf["json"] or {}).get("error", {}).get("code") == "CSRF_INVALID" and sess_after_403["status"] == 200, {"status": lo_no_csrf["status"], "error": (lo_no_csrf["json"] or {}).get("error"), "session_after_403": sess_after_403["status"]})
        check("logout_with_csrf_204_clear_cookie_old_401_audit_id3", lo_ok["status"] == 204 and lo_ok["body"] == b"" and clear_scs == [f"{COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0"] and old_after_lo["status"] == 401 and len(ev) == 2 and e3.get("id") == 3 and e3.get("action") == "auth.logout" and e3.get("result") == "success" and e3.get("actor") == "admin" and e3.get("sourceIp") == "127.0.0.1" and e3.get("target") == "auth" and e3.get("detail") == {}, {"logout_status": lo_ok["status"], "clear_cookie": clear_scs, "old_cookie_session": old_after_lo["status"], "audit_tail": e3})
        # ---- login2 before restart; restart session invalidation & id continuation ----
        r2 = login(port, ADMIN, PASSWORD)
        sid2 = parse_session_cookie(set_cookie(r2["headers_raw"])[0])[1]; csrf2 = (r2["json"] or {}).get("csrfToken", ""); cookie2 = f"{COOKIE}={sid2}"
        secrets_seen["session_ids"].append(sid2); secrets_seen["csrf"].append(csrf2)
        ev_before_restart = audit_events()
        check("login2_before_restart_audit_id4", r2["status"] == 200 and [e["id"] for e in ev_before_restart] == [2, 3, 4] and ev_before_restart[-1]["action"] == "auth.login.success", {"ids": [e["id"] for e in ev_before_restart]})
        st1 = stop_server(p1, so1, se1)
        p2, so2, se2, startup2 = start_server(port, "run2")
        audit_after_restart = audit_events()
        old_after_restart = req(port, "GET", "/api/auth/session", cookie=cookie2)
        r3 = login(port, ADMIN, PASSWORD)
        sc3s = set_cookie(r3["headers_raw"]); sid3 = parse_session_cookie(sc3s[0])[1] if sc3s else ""; csrf3 = (r3["json"] or {}).get("csrfToken", ""); cookie3 = f"{COOKIE}={sid3}"
        if sid3: secrets_seen["session_ids"].append(sid3)
        if csrf3: secrets_seen["csrf"].append(csrf3)
        ev3 = audit_events()
        check("graceful_stop_restart_and_old_cookie_401", st1["rc"] == 0 and st1["helper_rc"] == 0 and startup2 is not None and old_after_restart["status"] == 401 and old_after_restart["json"]["error"]["code"] == "UNAUTHENTICATED", {"run1_exit": st1, "run2_startup_s": startup2, "old_cookie2_after_restart": old_after_restart["status"]})
        check("F01_restart_retains_events_no_id1_new_login_id5", [e["id"] for e in audit_after_restart] == [2, 3, 4] and r3["status"] == 200 and [e["id"] for e in ev3] == [2, 3, 4, 5] and ev3[-1]["action"] == "auth.login.success" and not any(e["id"] == 1 for e in ev3), {"ids_after_restart_before_login": [e["id"] for e in audit_after_restart], "ids_after_login3": [e["id"] for e in ev3], "actions": [(e["id"], e["action"]) for e in ev3]})

        # ---- 400 malformed/missing fields: no count, no audit, no extend (fresh IP 127.0.0.8) ----
        a_before_400 = len(audit_events())
        bad1 = req(port, "POST", "/api/auth/login", body=b"not-json", source="127.0.0.8", headers={"Content-Type": "application/json"})
        bad2 = req(port, "POST", "/api/auth/login", body={"username": "admin"}, source="127.0.0.8")
        ev_after_400 = audit_events()
        bans_after_400 = read_bans()
        wrong8 = login(port, ADMIN, "wrong-password", source="127.0.0.8")
        check("400_malformed_missing_no_count_no_audit_then_failure1", bad1["status"] == 400 and bad2["status"] == 400 and len(ev_after_400) == a_before_400 and not any(r.get("ip") == "127.0.0.8" for r in bans_after_400.get("records", [])) and wrong8["status"] == 401 and (wrong8["json"] or {}).get("failedCount") == 1 and (wrong8["json"] or {}).get("remainingAttempts") == 4, {"bad_json": [bad1["status"], bad1["json"]], "bad_missing": [bad2["status"], bad2["json"]], "audit_before_after": [a_before_400, len(ev_after_400)], "first_failure": [wrong8["status"], wrong8["json"]]})

        # ---- Failure ladder real boundary: 127.0.0.2: login success -> 4x401 -> 5th 429 + session invalidation + lock no count/extend ----
        rb = login(port, ADMIN, PASSWORD, source="127.0.0.2")
        sidb = parse_session_cookie(set_cookie(rb["headers_raw"])[0])[1]; csrfb = (rb["json"] or {}).get("csrfToken", ""); cookieb = f"{COOKIE}={sidb}"
        secrets_seen["session_ids"].append(sidb); secrets_seen["csrf"].append(csrfb)
        sess_b_before = req(port, "GET", "/api/auth/session", cookie=cookieb, source="127.0.0.2")
        fails = [login(port, ADMIN, "wrong-password", source="127.0.0.2") for _ in range(4)]
        last_id_before5 = max(e["id"] for e in audit_events())
        fifth = login(port, ADMIN, "wrong-password", source="127.0.0.2")
        retry5 = fifth["headers"].get("retry-after")
        ban5 = (fifth["json"] or {}).get("ban") or {}
        bans_after5 = read_bans(); rec2 = next((r for r in bans_after5.get("records", []) if r.get("ip") == "127.0.0.2"), None)
        ev5 = audit_events(); fail5 = next((e for e in ev5 if e["id"] == last_id_before5 + 1), {})
        s_b_after = req(port, "GET", "/api/auth/session", cookie=cookieb, source="127.0.0.2")
        bans_b_after = req(port, "GET", "/api/bans", cookie=cookieb, source="127.0.0.2")
        audit_b_after = req(port, "GET", "/api/audit", cookie=cookieb, source="127.0.0.2")
        check("fail_1_to_4_401_counts_and_remaining", all(f["status"] == 401 and (f["json"] or {}).get("error", {}).get("code") == "INVALID_CREDENTIALS" and (f["json"] or {}).get("failedCount") == i + 1 and (f["json"] or {}).get("remainingAttempts") == 4 - i for i, f in enumerate(fails)), [(f["status"], (f["json"] or {}).get("failedCount"), (f["json"] or {}).get("remainingAttempts")) for f in fails])
        check("fifth_failure_429_ban_retry_after_60_and_persisted_bans", fifth["status"] == 429 and (fifth["json"] or {}).get("error", {}).get("code") == "IP_BANNED" and ban5.get("ip") == "127.0.0.2" and ban5.get("failedCount") == 5 and ban5.get("permanent") is False and bool(ban5.get("lockedUntil")) and ban5.get("retryAfterSeconds") == 60 and retry5 == "60" and rec2 is not None and rec2.get("failedCount") == 5 and rec2.get("permanent") is False and rec2.get("bannedUntil") == ban5.get("lockedUntil"), {"status": fifth["status"], "retry_after": retry5, "ban": ban5, "bans_record": rec2})
        check("fifth_failure_audit_failure_triggeredBan_ban_1m", fail5.get("action") == "auth.login.failure" and fail5.get("result") == "failure" and fail5.get("detail", {}).get("failedCount") == 5 and fail5.get("detail", {}).get("triggeredBan") is True and fail5.get("detail", {}).get("banStage") == "1m" and fail5.get("sourceIp") == "127.0.0.2", fail5)
        check("F02_triggered_ban_invalidates_old_cookie_all_protected_401", sess_b_before["status"] == 200 and s_b_after["status"] == 401 and bans_b_after["status"] == 401 and audit_b_after["status"] == 401, {"before": sess_b_before["status"], "after_session_bans_audit": [s_b_after["status"], bans_b_after["status"], audit_b_after["status"]]})
        # lock: wrong and correct password while locked -> 429, failedCount stays 5, bannedUntil unchanged
        locked_until_5 = rec2.get("bannedUntil") if rec2 else None
        last_before_lock = max(e["id"] for e in audit_events())
        lock_wrong = login(port, ADMIN, "wrong-password", source="127.0.0.2")
        lock_correct = login(port, ADMIN, PASSWORD, source="127.0.0.2")
        ev_lock = audit_events(); blocked_ev = [e for e in ev_lock if e["id"] > last_before_lock]
        rec2_locked = next((r for r in read_bans().get("records", []) if r.get("ip") == "127.0.0.2"), None)
        check("locked_attempts_429_no_count_no_extend_audit_blocked", lock_wrong["status"] == 429 and lock_correct["status"] == 429 and (lock_wrong["json"] or {}).get("ban", {}).get("failedCount") == 5 and (lock_correct["json"] or {}).get("ban", {}).get("failedCount") == 5 and lock_wrong["headers"].get("retry-after") is not None and rec2_locked is not None and rec2_locked.get("failedCount") == 5 and rec2_locked.get("bannedUntil") == locked_until_5 and len(blocked_ev) == 2 and all(e.get("action") == "auth.login.blocked" and e.get("result") == "denied" and e.get("sourceIp") == "127.0.0.2" for e in blocked_ev), {"wrong": [lock_wrong["status"], lock_wrong["headers"].get("retry-after"), (lock_wrong["json"] or {}).get("ban")], "correct_during_lock": [lock_correct["status"], lock_correct["headers"].get("retry-after")], "record_after": rec2_locked, "blocked_audit": [(e.get("id"), e.get("action"), e.get("result")) for e in blocked_ev]})

        # ---- Real escalation boundaries via persisted unlocked records: 9->10 (600s), 14->15 (permanent) ----
        add_ban_record("127.0.0.5", 9, False, now_iso(-60))
        loaded5 = wait_audit(lambda evs: any(e.get("action") == "bans.reload" and e.get("result") == "success" and e.get("detail", {}).get("changed") is True for e in evs), timeout=3.0, since_id=max(e["id"] for e in audit_events()) - 1)
        last_before10 = max(e["id"] for e in audit_events())
        tenth = login(port, ADMIN, "wrong-password", source="127.0.0.5")
        ev10 = audit_events(); e10 = next((e for e in ev10 if e["id"] == last_before10 + 1), {})
        rec5 = next((r for r in read_bans().get("records", []) if r.get("ip") == "127.0.0.5"), None)
        check("hot_reload_loaded_0_5_and_9to10_429_retry_after_600_ban_10m", loaded5 and tenth["status"] == 429 and (tenth["json"] or {}).get("ban", {}).get("failedCount") == 10 and (tenth["json"] or {}).get("ban", {}).get("permanent") is False and (tenth["json"] or {}).get("ban", {}).get("retryAfterSeconds") == 600 and tenth["headers"].get("retry-after") == "600" and e10.get("detail", {}).get("failedCount") == 10 and e10.get("detail", {}).get("triggeredBan") is True and e10.get("detail", {}).get("banStage") == "10m" and rec5 is not None and rec5.get("failedCount") == 10 and rec5.get("permanent") is False, {"hot_loaded": loaded5, "status": tenth["status"], "retry_after": tenth["headers"].get("retry-after"), "ban": (tenth["json"] or {}).get("ban"), "audit": e10, "bans_record": rec5})
        add_ban_record("127.0.0.6", 14, False, now_iso(-60))
        last_before_reload6 = max(e["id"] for e in audit_events())
        loaded6 = wait_audit(lambda evs: any(e.get("action") == "bans.reload" and e.get("result") == "success" for e in evs), timeout=3.0, since_id=last_before_reload6)
        last_before15 = max(e["id"] for e in audit_events())
        fifteenth = login(port, ADMIN, "wrong-password", source="127.0.0.6")
        ev15 = audit_events(); e15 = next((e for e in ev15 if e["id"] == last_before15 + 1), {})
        rec6 = next((r for r in read_bans().get("records", []) if r.get("ip") == "127.0.0.6"), None)
        check("hot_reload_loaded_0_6_and_14to15_permanent_no_retry_after", loaded6 and fifteenth["status"] == 429 and (fifteenth["json"] or {}).get("ban", {}).get("failedCount") == 15 and (fifteenth["json"] or {}).get("ban", {}).get("permanent") is True and (fifteenth["json"] or {}).get("ban", {}).get("lockedUntil") is None and (fifteenth["json"] or {}).get("ban", {}).get("retryAfterSeconds") is None and "retry-after" not in fifteenth["headers"] and e15.get("detail", {}).get("failedCount") == 15 and e15.get("detail", {}).get("triggeredBan") is True and e15.get("detail", {}).get("banStage") == "permanent" and rec6 is not None and rec6.get("failedCount") == 15 and rec6.get("permanent") is True and rec6.get("bannedUntil") is None, {"hot_loaded": loaded6, "status": fifteenth["status"], "retry_after": fifteenth["headers"].get("retry-after"), "ban": (fifteenth["json"] or {}).get("ban"), "audit": e15, "bans_record": rec6})

        # ---- Success clears existing record (fresh IP 127.0.0.7): 2 failures -> success -> next failure restarts at 1 ----
        w1 = login(port, ADMIN, "wrong-password", source="127.0.0.7")
        w2 = login(port, ADMIN, "wrong-password", source="127.0.0.7")
        ok7 = login(port, ADMIN, PASSWORD, source="127.0.0.7")
        ev7 = audit_events(); evid7 = max(e["id"] for e in ev7)
        recs7 = read_bans().get("records", [])
        w3 = login(port, ADMIN, "wrong-password", source="127.0.0.7")
        ev7b = audit_events(); last7 = ev7b[-1] if ev7b else {}
        check("successful_login_clears_record_and_resets_counter", w1["status"] == 401 and (w1["json"] or {}).get("failedCount") == 1 and w2["status"] == 401 and (w2["json"] or {}).get("failedCount") == 2 and ok7["status"] == 200 and not any(r.get("ip") == "127.0.0.7" for r in recs7) and w3["status"] == 401 and (w3["json"] or {}).get("failedCount") == 1 and last7.get("action") == "auth.login.failure" and last7.get("detail", {}).get("failedCount") == 1 and last7.get("detail", {}).get("triggeredBan") is False, {"w1": [w1["status"], (w1["json"] or {}).get("failedCount")], "w2": [w2["status"], (w2["json"] or {}).get("failedCount")], "success": ok7["status"], "records_after_success": recs7, "next_failure": [w3["status"], (w3["json"] or {}).get("failedCount")]})

        # ---- External hot reload with legacy session 127.0.0.3, XFF spoof, Invalid preserves state, Deleted clears/recreates ----
        r3rd = login(port, ADMIN, PASSWORD, source="127.0.0.3")
        sid3rd = parse_session_cookie(set_cookie(r3rd["headers_raw"])[0])[1]; csrf3rd = (r3rd["json"] or {}).get("csrfToken", ""); cookie3rd = f"{COOKIE}={sid3rd}"
        secrets_seen["session_ids"].append(sid3rd); secrets_seen["csrf"].append(csrf3rd)
        pre3 = req(port, "GET", "/api/auth/session", cookie=cookie3rd, source="127.0.0.3")
        last_before_load3 = max(e["id"] for e in audit_events())
        add_ban_record("127.0.0.3", 15, True, None)
        loaded3 = wait_audit(lambda evs: any(e.get("action") == "bans.reload" and e.get("result") == "success" and e.get("detail", {}).get("changed") is True for e in evs), timeout=3.0, since_id=last_before_load3)
        post3 = req(port, "GET", "/api/auth/session", cookie=cookie3rd, source="127.0.0.3")
        post3_bans = req(port, "GET", "/api/bans", cookie=cookie3rd, source="127.0.0.3")
        post3_audit = req(port, "GET", "/api/audit", cookie=cookie3rd, source="127.0.0.3")
        reload_ev = [e for e in audit_events() if e["id"] > last_before_load3 and e.get("action") == "bans.reload"]
        last_before_xff = max(e["id"] for e in audit_events())
        xff_login = login(port, ADMIN, PASSWORD, source="127.0.0.3", headers={"X-Forwarded-For": "198.51.100.77", "X-Real-IP": "198.51.100.78"})
        ev_xff = audit_events(); xff_ev = ev_xff[-1] if ev_xff else {}
        check("external_bans_reload_invalidates_legacy_session_and_audits_Loaded", pre3["status"] == 200 and loaded3 and post3["status"] == 401 and post3_bans["status"] == 401 and post3_audit["status"] == 401 and any(e.get("actor") == "system" and e.get("sourceIp") == "system" and e.get("target") == "bans" and e.get("result") == "success" and e.get("detail", {}).get("changed") is True for e in reload_ev), {"before": pre3["status"], "after_session_bans_audit": [post3["status"], post3_bans["status"], post3_audit["status"]], "reload_audit": reload_ev})
        check("XFF_spoof_cannot_bypass_ban_source_is_TCP_peer", xff_login["status"] == 429 and (xff_login["json"] or {}).get("error", {}).get("code") == "IP_BANNED" and (xff_login["json"] or {}).get("ban", {}).get("ip") == "127.0.0.3" and (xff_login["json"] or {}).get("ban", {}).get("permanent") is True and "retry-after" not in xff_login["headers"] and xff_ev.get("action") == "auth.login.blocked" and xff_ev.get("sourceIp") == "127.0.0.3" and xff_ev.get("detail", {}).get("permanent") is True, {"status": xff_login["status"], "ban": (xff_login["json"] or {}).get("ban"), "audit": {"id": xff_ev.get("id"), "sourceIp": xff_ev.get("sourceIp"), "action": xff_ev.get("action"), "result": xff_ev.get("result")}})
        bans_at_peak = req(port, "GET", "/api/bans", cookie=cookie3)
        # Invalid bans.json: preserve old state, do not overwrite bad file, audit Invalid
        invalid_bytes = b"{ this is definitely not valid bans json\n"
        bad_path = DATA / "bans.json"; tmp_bad = DATA / "bans.json.tse-tmp"; tmp_bad.write_bytes(invalid_bytes); os.replace(tmp_bad, bad_path)
        last_before_invalid = max(e["id"] for e in audit_events())
        invalid_seen = wait_audit(lambda evs: any(e.get("action") == "bans.reload" and e.get("result") == "failure" for e in evs), timeout=3.0, since_id=last_before_invalid)
        time.sleep(0.4)
        bad_unchanged = bad_path.read_bytes() == invalid_bytes
        blocked_after_invalid = login(port, ADMIN, PASSWORD, source="127.0.0.3")
        inv_ev = [e for e in audit_events() if e["id"] > last_before_invalid and e.get("action") == "bans.reload" and e.get("result") == "failure"]
        check("invalid_bans_file_preserves_old_state_not_overwritten_audit_Invalid", invalid_seen and bad_unchanged and blocked_after_invalid["status"] == 429 and (blocked_after_invalid["json"] or {}).get("ban", {}).get("ip") == "127.0.0.3" and len(inv_ev) == 1 and inv_ev[0].get("actor") == "system" and inv_ev[0].get("target") == "bans" and "reason" in inv_ev[0].get("detail", {}), {"invalid_seen": invalid_seen, "bad_file_unchanged": bad_unchanged, "login_still_blocked": [blocked_after_invalid["status"], (blocked_after_invalid["json"] or {}).get("ban")], "invalid_audit": inv_ev})
        # Delete bans.json: clear records, recreate empty valid file, audit Deleted; previously banned IP can login again
        last_before_delete = max(e["id"] for e in audit_events())
        bad_path.unlink()
        deleted_seen = wait_audit(lambda evs: any(e.get("action") == "bans.reload" and e.get("result") == "success" and e.get("detail", {}).get("deleted") is True for e in evs), timeout=3.0, since_id=last_before_delete)
        time.sleep(0.3)
        recreated = read_bans() if bad_path.exists() else None
        login_after_delete = login(port, ADMIN, PASSWORD, source="127.0.0.3")
        del_ev = [e for e in audit_events() if e["id"] > last_before_delete and e.get("action") == "bans.reload" and e.get("detail", {}).get("deleted") is True]
        check("deleted_bans_file_clears_state_recreates_empty_audits_Deleted_and_recovers", deleted_seen and recreated is not None and recreated.get("version") == 1 and recreated.get("records") == [] and login_after_delete["status"] == 200 and len(del_ev) == 1 and del_ev[0].get("result") == "success" and del_ev[0].get("detail", {}).get("recordCount") == 0, {"deleted_seen": deleted_seen, "recreated": recreated, "login_after_delete": login_after_delete["status"], "deleted_audit": del_ev})

        # ---- bans view, audit query, full audit contract/order ----
        bans_final = bans_at_peak
        view_by_ip = {r["ip"]: r for r in (bans_final["json"] or {}).get("records", [])}
        check("bans_view_contains_locked_ips_with_contract_fields", bans_final["status"] == 200 and all(ip in view_by_ip for ip in ("127.0.0.2", "127.0.0.5", "127.0.0.6")) and view_by_ip["127.0.0.5"]["stage"] == "ban_10m" and view_by_ip["127.0.0.5"]["active"] is True and view_by_ip["127.0.0.6"]["stage"] == "permanent" and view_by_ip["127.0.0.6"]["permanent"] is True and view_by_ip["127.0.0.6"]["active"] is True and all(set(r.keys()) == {"ip", "failedCount", "permanent", "bannedUntil", "active", "stage", "updatedAt"} for r in view_by_ip.values()), {"status": bans_final["status"], "ips": sorted(view_by_ip.keys()), "sample_10m": view_by_ip.get("127.0.0.5"), "sample_perm": view_by_ip.get("127.0.0.6")})
        audits_api = req(port, "GET", "/api/audit?limit=500", cookie=cookie3)
        items = (audits_api["json"] or {}).get("items", [])
        ev_final = audit_events()
        ids_file = [e["id"] for e in ev_final]; ids_api = [e["id"] for e in items]
        actions = {e["action"] for e in ev_final}
        required_fields = {"id", "ts", "actor", "sourceIp", "action", "target", "result", "detail"}
        fields_ok = all(required_fields.issubset(set(e.keys())) and TS_RE.match(e.get("ts", "")) and e.get("result") in ("success", "failure", "denied") and isinstance(e.get("detail"), dict) for e in ev_final)
        check("audit_contract_ids_contiguous_actions_fields_and_api_order", audits_api["status"] == 200 and ids_file == list(range(2, 2 + len(ids_file))) and ids_api == list(reversed(ids_file)) and fields_ok and {"auth.login.success", "auth.login.failure", "auth.login.blocked", "auth.logout", "bans.reload"}.issubset(actions) and "nextCursor" in (audits_api["json"] or {}), {"ids_file": ids_file, "ids_api_equal_reversed_file": ids_api == list(reversed(ids_file)), "actions": sorted(actions), "fields_ok": fields_ok, "nextCursor": (audits_api["json"] or {}).get("nextCursor")})
        reload_filter = req(port, "GET", "/api/audit?action=bans.reload&limit=50", cookie=cookie3)
        rf_items = (reload_filter["json"] or {}).get("items", [])
        check("audit_query_filter_bans_reload", reload_filter["status"] == 200 and len(rf_items) >= 4 and all(i.get("action") == "bans.reload" for i in rf_items), {"count": len(rf_items), "results": [(i.get("id"), i.get("result")) for i in rf_items]})

        # ---- secrets / logs / audit negative checks ----
        out1 = read_text(TMP / "stdout-run1.log"); out2 = read_text(TMP / "stdout-run2.log")
        err_all = read_text(TMP / "stderr-run1.log") + read_text(TMP / "stderr-run2.log")
        logfile = read_text(DATA / "logs" / "server.log")
        audit_text = audit_file().read_text(encoding="utf-8")
        all_resp = [r1, r2, r3, h, s_ok, s_none, s_forged, lo_no_csrf, lo_ok, old_after_lo, old_after_restart, bad1, bad2, wrong8, rb, sess_b_before, fifth, s_b_after, bans_b_after, audit_b_after, lock_wrong, lock_correct, tenth, fifteenth, w1, w2, ok7, w3, r3rd, pre3, post3, post3_bans, post3_audit, xff_login, blocked_after_invalid, login_after_delete, bans_r, audit_r, audit_unauth, audit_badq, sess_after_403, bans_final, audits_api, reload_filter]
        all_resp += fails
        resp_text = "\n".join(r["body"].decode("utf-8", "replace") for r in all_resp)
        log_corpus = "\n".join([out1, out2, err_all, logfile, audit_text])
        # CSRF is legitimately returned in login/session success bodies (contract), but must not appear in logs, audit, or any other/error response body.
        non_csrf_resp_text = "\n".join(r["body"].decode("utf-8", "replace") for r in all_resp if "csrfToken" not in (r["json"] or {}))
        sid_absent = all(sid not in (resp_text + log_corpus) for sid in secrets_seen["session_ids"]); csrf_absent = all(c not in (log_corpus + non_csrf_resp_text) for c in secrets_seen["csrf"]); pw_absent = PASSWORD not in (resp_text + log_corpus)
        check("secrets_password_session_csrf_not_in_logs_audit_or_other_responses", sid_absent and csrf_absent and pw_absent, {"password_absent_everywhere": pw_absent, "session_ids_absent_resp_and_logs_audit": sid_absent, "csrf_absent_logs_audit_and_non_session_bodies": csrf_absent, "counts": {"sessions": len(secrets_seen["session_ids"]), "csrf": len(secrets_seen["csrf"])}})
        log_markers = ["bans.json 外部修改已热加载生效", "bans.json 非法，保留最近有效状态且不覆盖坏文件", "bans.json 被删除，已清空记录并重建空文件"]
        check("server_log_jsonl_contains_reload_markers_and_valid_lines", all(m in logfile for m in log_markers) and all(json.loads(l).get("ts") for l in logfile.splitlines() if l.strip()), {"markers": {m: (m in logfile) for m in log_markers}, "log_bytes": len(logfile.encode())})
        # ---- stop run2 ----
        st2 = stop_server(p2, so2, se2)
        tl = subprocess.run(["tasklist", "/FI", "IMAGENAME eq httpx-server.exe", "/NH"], capture_output=True, text=True, timeout=10)
        check("run2_ctrl_c_graceful_exit_0_no_residual", st2["rc"] == 0 and st2["helper_rc"] == 0 and "httpx-server.exe" not in (tl.stdout or ""), {"stop2": st2, "tasklist": (tl.stdout or "").strip()[:140]})
        summary = {"when": datetime.datetime.now().astimezone().isoformat(timespec="seconds"), "port": port, "run1": {"pid": p1.pid, "startup_s": startup, "stop": st1}, "run2": {"pid": p2.pid, "startup_s": startup2, "stop": st2}, "audit_events": len(ev_final), "ids": ids_file, "actions": sorted(actions), "bans_final_records": len(view_by_ip)}
    except Exception as exc:  # noqa: BLE001
        check("harness_exception", False, repr(exc))
        try:
            if p1.poll() is None: stop_server(p1, so1, se1)
            if 'p2' in locals() and p2.poll() is None: stop_server(p2, so2, se2)
        except Exception: pass
        summary = {"exception": repr(exc)}
    out = {"summary": summary, "checks_total": len(CHECKS), "checks_passed": sum(1 for c in CHECKS if c["ok"]), "checks_failed": sum(1 for c in CHECKS if not c["ok"]), "checks": CHECKS}
    (EV / "wp09-e2e-results.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
    print("SUMMARY", json.dumps({"total": len(CHECKS), "passed": out["checks_passed"], "failed": out["checks_failed"]}), flush=True)
    return 0 if all(c["ok"] for c in CHECKS) else 1


if __name__ == "__main__":
    sys.exit(main())