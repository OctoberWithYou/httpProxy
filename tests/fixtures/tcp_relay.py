"""Controllable transparent TCP relay for tunnel fault-injection tests.

Topology:  client -> [TcpRelay listen port] -> real instance tunnelPort (TLS passthrough)

The relay never parses TLS or HPX3; it only forwards bytes and exposes controls:
    pause() / resume()        freeze forwarding in BOTH directions (silent half-open link)
    freeze_s2c(True/False)    freeze only server->client bytes (or restore)
    freeze_c2s(True/False)    freeze only client->server bytes (or restore)
    rst_to_server()           abort every connection with RST on both sides (abrupt death)
    close_all()               graceful FIN close of every connection
    stats() / reset_stats()   byte & burst counters per direction (+ accepted/active totals)
    port                      local listener port to pass as --server-port to httpx-client

Why a relay instead of killing the client: it lets tests model a half-open TCP
connection deterministically (R-59) and attribute request handling to a specific
client in multi-client tests (R-62) without depending on product logs.

Usage::

    from tcp_relay import TcpRelay
    relay = TcpRelay("127.0.0.1", tunnel_port).start()
    client = start_client(server_port=relay.port, ...)
    ...
    relay.pause(); relay.resume(); relay.stats(); relay.stop()
"""
from __future__ import annotations

import socket
import struct
import threading
import time


def _rst_close(sock: socket.socket) -> None:
    try:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    except OSError:
        pass
    try:
        sock.close()
    except OSError:
        pass


class _RelayStats:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.reset()

    def reset(self) -> None:
        with self._lock:
            self.c2s_bytes = 0
            self.s2c_bytes = 0
            self.c2s_bursts = 0
            self.s2c_bursts = 0
            self.total_connections = 0
            self.active = 0
            self.peak_active = 0

    def accepted(self) -> None:
        with self._lock:
            self.total_connections += 1
            self.active += 1
            self.peak_active = max(self.peak_active, self.active)

    def closed(self) -> None:
        with self._lock:
            self.active = max(0, self.active - 1)

    def forwarded(self, direction: str, n: int) -> None:
        with self._lock:
            if direction == "c2s":
                self.c2s_bytes += n
                self.c2s_bursts += 1
            else:
                self.s2c_bytes += n
                self.s2c_bursts += 1

    def snapshot(self) -> dict:
        with self._lock:
            return {
                "c2s_bytes": self.c2s_bytes, "s2c_bytes": self.s2c_bytes,
                "c2s_bursts": self.c2s_bursts, "s2c_bursts": self.s2c_bursts,
                "total_connections": self.total_connections, "active": self.active,
                "peak_active": self.peak_active,
            }


class TcpRelay:
    """Transparent TCP relay with pause/freeze/RST controls (see module docstring)."""

    def __init__(self, target_host: str, target_port: int, *, listen_host: str = "127.0.0.1", listen_port: int = 0) -> None:
        self.target_host = target_host
        self.target_port = int(target_port)
        self.listen_host = listen_host
        self.requested_port = int(listen_port)
        self.port: int | None = None
        self._stats = _RelayStats()
        self._run_event = threading.Event()       # cleared => paused (both directions)
        self._c2s_event = threading.Event()
        self._s2c_event = threading.Event()
        self._stop_event = threading.Event()
        self._listener: socket.socket | None = None
        self._accept_thread: threading.Thread | None = None
        self._pairs_lock = threading.Lock()
        self._pairs: list[tuple[socket.socket, socket.socket]] = []
        self._threads: list[threading.Thread] = []

    # -- lifecycle -----------------------------------------------------------
    def start(self) -> "TcpRelay":
        self._run_event.set()
        self._c2s_event.set()
        self._s2c_event.set()
        self._stop_event.clear()
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind((self.listen_host, self.requested_port))
        listener.listen(64)
        listener.settimeout(0.2)
        self._listener = listener
        self.port = int(listener.getsockname()[1])
        self._accept_thread = threading.Thread(target=self._accept_loop, name=f"tcp-relay-accept-{self.port}", daemon=True)
        self._accept_thread.start()
        return self

    def stop(self) -> None:
        self._stop_event.set()
        self._run_event.set()
        self._c2s_event.set()
        self._s2c_event.set()
        try:
            if self._listener is not None:
                self._listener.close()
        except OSError:
            pass
        self.close_all(force=False)
        if self._accept_thread is not None:
            self._accept_thread.join(timeout=2.0)
        for thread in list(self._threads):
            thread.join(timeout=1.0)

    def __enter__(self) -> "TcpRelay":
        return self.start()

    def __exit__(self, exc_type, exc, tb) -> None:
        self.stop()

    # -- controls ------------------------------------------------------------
    def pause(self) -> None:
        """Stop forwarding in both directions (existing TCP connections stay open)."""
        self._run_event.clear()

    def resume(self) -> None:
        self._run_event.set()

    def freeze_s2c(self, frozen: bool = True) -> None:
        self._s2c_event.set() if not frozen else self._s2c_event.clear()

    def freeze_c2s(self, frozen: bool = True) -> None:
        self._c2s_event.set() if not frozen else self._c2s_event.clear()

    def stats(self) -> dict:
        snap = self._stats.snapshot()
        snap["paused"] = not self._run_event.is_set()
        snap["s2c_frozen"] = not self._s2c_event.is_set()
        snap["c2s_frozen"] = not self._c2s_event.is_set()
        snap["port"] = self.port
        return snap

    def reset_stats(self) -> None:
        self._stats.reset()

    def _pairs_snapshot(self) -> list[tuple[socket.socket, socket.socket]]:
        with self._pairs_lock:
            return list(self._pairs)

    def rst_to_server(self) -> None:
        """Abort all relayed connections with RST on both legs (abrupt client death as seen by server)."""
        pairs = self._pairs_snapshot()
        with self._pairs_lock:
            self._pairs.clear()
        for client_sock, upstream_sock in pairs:
            _rst_close(upstream_sock)
            _rst_close(client_sock)

    def close_all(self, force: bool = False) -> None:
        pairs = self._pairs_snapshot()
        with self._pairs_lock:
            self._pairs.clear()
        for client_sock, upstream_sock in pairs:
            if force:
                _rst_close(upstream_sock)
                _rst_close(client_sock)
            else:
                for sock in (upstream_sock, client_sock):
                    try:
                        sock.shutdown(socket.SHUT_RDWR)
                    except OSError:
                        pass
                    try:
                        sock.close()
                    except OSError:
                        pass

    # -- internals -----------------------------------------------------------
    def _accept_loop(self) -> None:
        while not self._stop_event.is_set():
            try:
                client_sock, _addr = self._listener.accept()  # type: ignore[union-attr]
            except socket.timeout:
                continue
            except OSError:
                break
            try:
                upstream = socket.create_connection((self.target_host, self.target_port), timeout=5.0)
            except OSError:
                try:
                    client_sock.close()
                except OSError:
                    pass
                continue
            self._stats.accepted()
            with self._pairs_lock:
                self._pairs.append((client_sock, upstream))
            managed = _RelayPair(self, client_sock, upstream)
            thread = threading.Thread(target=managed.run, name=f"tcp-relay-pair-{self.port}", daemon=True)
            self._threads.append(thread)
            thread.start()
            # Keep the thread registry bounded during long runs.
            if len(self._threads) > 256:
                self._threads = [t for t in self._threads if t.is_alive()]


class _RelayPair:
    """One accepted connection: two forwarding threads with shared lifecycle."""

    def __init__(self, relay: TcpRelay, client_sock: socket.socket, upstream_sock: socket.socket) -> None:
        self.relay = relay
        self.client_sock = client_sock
        self.upstream_sock = upstream_sock
        self._finished = 0
        self._lock = threading.Lock()

    def run(self) -> None:
        t1 = threading.Thread(target=self._forward, args=(self.client_sock, self.upstream_sock, "c2s", self.relay._c2s_event), daemon=True)
        t2 = threading.Thread(target=self._forward, args=(self.upstream_sock, self.client_sock, "s2c", self.relay._s2c_event), daemon=True)
        t1.start()
        t2.start()
        t1.join()
        t2.join()
        for sock in (self.client_sock, self.upstream_sock):
            try:
                sock.close()
            except OSError:
                pass
        self.relay._stats.closed()
        with self.relay._pairs_lock:
            try:
                self.relay._pairs.remove((self.client_sock, self.upstream_sock))
            except ValueError:
                pass

    def _forward(self, src: socket.socket, dst: socket.socket, direction: str, direction_event: threading.Event) -> None:
        relay = self.relay
        try:
            src.settimeout(0.2)
        except OSError:
            return
        while not relay._stop_event.is_set():
            # Wait while paused/frozen; short waits keep stop responsive.
            if not relay._run_event.wait(timeout=0.05) or not direction_event.wait(timeout=0.05):
                continue
            try:
                data = src.recv(65536)
            except socket.timeout:
                continue
            except OSError:
                break
            if not data:
                break
            # Re-check pause after recv: a paused relay must not forward stale bytes.
            while not relay._stop_event.is_set() and not relay._run_event.is_set():
                time.sleep(0.02)
            if relay._stop_event.is_set():
                break
            try:
                dst.sendall(data)
            except OSError:
                break
            relay._stats.forwarded(direction, len(data))
        try:
            dst.shutdown(socket.SHUT_WR)
        except OSError:
            pass