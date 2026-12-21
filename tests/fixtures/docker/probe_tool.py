#!/usr/bin/env python3
"""Stdlib-only probe tool executed *inside* Docker E2E containers.

It has no third-party dependencies and deliberately speaks plain HTTP/1.1 so
the same binary can be copied into the tools image (Dockerfile.tools).

Commands:
    request --url URL [--method GET] [--header "K: V"]... [--json JSON | --body-str TEXT | --body-b64 B64]
            [--timeout SECONDS] [--insecure]
        -> {"status": int, "headers": [[k,v],...], "json": <parsed or null>,
            "text": "...", "setCookie": [...], "elapsedMs": number}
    tcp --host HOST --port PORT [--timeout SECONDS]
        -> {"connected": bool, "error": null|string}

``--insecure`` is always applied for https because in-cluster traffic uses the
product's self-signed certificate; the tool is test-only and never shipped.
"""
from __future__ import annotations

import argparse
import base64
import http.client
import json
import socket
import ssl
import sys
import time
from urllib.parse import urlsplit


def _headers(raw_headers: list[str]) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for item in raw_headers:
        if ":" not in item:
            raise SystemExit(f"bad --header (expected 'Name: value'): {item!r}")
        name, value = item.split(":", 1)
        out.append((name.strip(), value.strip()))
    return out


def _request(args) -> int:
    parts = urlsplit(args.url)
    scheme = parts.scheme.lower()
    host = parts.hostname or "127.0.0.1"
    port = parts.port or (443 if scheme == "https" else 80)
    path = parts.path or "/"
    if parts.query:
        path += "?" + parts.query
    headers = _headers(args.header)
    body: bytes | None = None
    if args.json is not None:
        body = args.json.encode("utf-8")
        if not any(k.lower() == "content-type" for k, _ in headers):
            headers.append(("Content-Type", "application/json"))
    elif args.body_str is not None:
        body = args.body_str.encode("utf-8")
    elif args.body_b64 is not None:
        body = base64.b64decode(args.body_b64)
    started = time.monotonic()
    if scheme == "https":
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
        conn = http.client.HTTPSConnection(host, port, timeout=args.timeout, context=ctx)
    else:
        conn = http.client.HTTPConnection(host, port, timeout=args.timeout)
    try:
        conn.putrequest(args.method, path, skip_host=any(k.lower() == "host" for k, _ in headers),
                        skip_accept_encoding=True)
        for name, value in headers:
            conn.putheader(name, value)
        if body is not None:
            conn.putheader("Content-Length", str(len(body)))
        conn.endheaders(body)
        resp = conn.getresponse()
        raw = resp.read()
        resp_headers = [[k, v] for k, v in resp.getheaders()]
        text = raw.decode("utf-8", "replace")
        parsed = None
        try:
            parsed = json.loads(text)
        except Exception:
            parsed = None
        out = {
            "status": resp.status,
            "headers": resp_headers,
            "json": parsed,
            "text": text[:8000],
            "setCookie": [v for k, v in resp.getheaders() if k.lower() == "set-cookie"],
            "elapsedMs": round((time.monotonic() - started) * 1000.0, 2),
        }
    except Exception as exc:  # network errors are reported as data, never tracebacks on stdout
        out = {"status": None, "error": f"{type(exc).__name__}: {exc}", "headers": [], "json": None,
               "text": "", "setCookie": [], "elapsedMs": round((time.monotonic() - started) * 1000.0, 2)}
    finally:
        try:
            conn.close()
        except Exception:
            pass
    sys.stdout.write(json.dumps(out, ensure_ascii=True) + "\n")
    return 0


def _tcp(args) -> int:
    started = time.monotonic()
    try:
        with socket.create_connection((args.host, args.port), timeout=args.timeout):
            out = {"connected": True, "error": None, "elapsedMs": round((time.monotonic() - started) * 1000.0, 2)}
    except OSError as exc:
        out = {"connected": False, "error": f"{type(exc).__name__}: {exc}",
               "elapsedMs": round((time.monotonic() - started) * 1000.0, 2)}
    sys.stdout.write(json.dumps(out, ensure_ascii=True) + "\n")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="In-container probe for Docker isolated-network E2E")
    sub = parser.add_subparsers(dest="command", required=True)

    req = sub.add_parser("request", help="perform one HTTP(S) request and print JSON")
    req.add_argument("--url", required=True)
    req.add_argument("--method", default="GET")
    req.add_argument("--header", action="append", default=[])
    req.add_argument("--json", default=None)
    req.add_argument("--body-str", default=None)
    req.add_argument("--body-b64", default=None)
    req.add_argument("--timeout", type=float, default=10.0)
    req.set_defaults(func=_request)

    tcp = sub.add_parser("tcp", help="check a TCP connection and print JSON")
    tcp.add_argument("--host", required=True)
    tcp.add_argument("--port", type=int, required=True)
    tcp.add_argument("--timeout", type=float, default=3.0)
    tcp.set_defaults(func=_tcp)

    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    sys.exit(main())