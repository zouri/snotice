"""Run against a native SNotice binary in a desktop session, never the user's config."""

import argparse
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid


def check(condition, detail):
    if not condition:
        raise RuntimeError(detail)


@contextmanager
def running(args, env, **options):
    # Windows GUI binaries need explicitly redirected handles for diagnostics.
    with subprocess.Popen(args, env=env, stderr=subprocess.PIPE, **options) as proc:
        def forward():
            for line in proc.stderr:
                sys.stderr.buffer.write(line)
                sys.stderr.buffer.flush()

        reader = threading.Thread(target=forward, daemon=True)
        reader.start()
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=5)
            reader.join(timeout=2)


def request(port, path, body=None, expected=200):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        data = json.dumps(body).encode() if body is not None else None
        conn.request("POST" if data else "GET", "/api/" + path, data,
                     {"Content-Type": "application/json"})
        response = conn.getresponse()
        raw = response.read()
        check(response.status == expected, (path, response.status, raw))
        return json.loads(raw)
    finally:
        conn.close()


def ready(proc, port):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        check(proc.poll() is None, f"Resident exited: {proc.returncode}")
        try:
            return request(port, "status")
        except ConnectionRefusedError:
            time.sleep(0.1)
    raise TimeoutError("Resident did not start")


def panel(binary, env, config):
    # The parent already owns the config lock and port. A second resident would fail.
    with running([binary, "--panel-child"], env, stdin=subprocess.PIPE,
                 stdout=subprocess.PIPE) as child:
        def reply(name, value):
            message = json.loads(child.stdout.readline())
            check(message["request"] == [name], message)
            send({"id": message["id"], "value": value})

        def send(message):
            child.stdin.write(json.dumps(message).encode() + b"\n")
            child.stdin.flush()

        timer = threading.Timer(40, child.kill)
        timer.start()
        try:
            reply("config", config)
            send({"tag": 1})
            reply("triggers", {})
            # Refresh is handled only after open_window has built its first scene.
            send({"tag": 16})
            reply("config", config)
            reply("triggers", {})
            child.stdin.close()
            check(child.wait(timeout=15) == 0, "Panel failed to exit on IPC EOF")
        finally:
            timer.cancel()


def x11_overlay(port, pid):
    from Xlib import X, display
    from Xlib.ext import shape

    connection = display.Display()
    root = connection.screen().root
    owner = connection.intern_atom("_NET_WM_PID")
    try:
        windows = [w for w in root.query_tree().children
                   if w.get_wm_name() == "SNotice"
                   and w.get_full_property(owner, X.AnyPropertyType).value[0] == pid]
        check(len(windows) == 1, windows)
        window = windows[0]
        check(not window.shape_get_rectangles(shape.SK.Input).rectangles, "Overlay captures input")
        deadline = time.monotonic() + 10
        frames = set()
        while window.get_attributes().map_state == X.IsViewable:
            check(time.monotonic() < deadline, "Overlay never hid")
            if len(frames) < 2:
                geo = window.get_geometry()
                check(geo.depth == 32 and geo.width == connection.screen().width_in_pixels,
                      "Expected a full-width ARGB overlay")
                data = window.get_image(0, 0, geo.width, geo.height, X.ZPixmap, 0xffffffff).data
                if any(data[3::4]):
                    frames.add(hash(data))
            time.sleep(0.1)
        check(len(frames) == 2, "No moving overlay pixels")
        request(port, "hooks/animation", {})
        check(window.get_attributes().map_state == X.IsViewable, "Overlay did not reopen")
        print("PASS: X11 input shape, moving pixels, hide and reuse")
    finally:
        connection.close()


def hook(name, effects, **cfg):
    return dict(id=name, name=name, type=0, enabled=True, fields=[],
                body="SNotice smoke test", fx=effects, cfg=cfg)


def run(args, root):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    missing = uuid.uuid4().hex
    config = dict(bind=f"127.0.0.1:{port}", allow="127.0.0.1", hooks=[
        hook("missing", [0, 4], tone=f"custom:{missing}.wav"),
        hook("movie", [0, 5], animation=f"custom:{missing}.mov"),
        hook("animation", [5], animation="builtin:speed"),
        hook("notice", [0]),
        dict(hook("paused", [0]), enabled=False),
    ])
    path = root / "config.json"
    original = json.dumps(config).encode()
    path.write_bytes(original)
    env = dict(os.environ, RUST_BACKTRACE="1", SNOTICE_CONFIG=str(path), SNOTICE_BIND=config["bind"],
               SNOTICE_ALLOW=config["allow"])
    with running([args.binary], env) as proc:
        status = ready(proc, port)
        caps = status["capabilities"]
        check(status["port"] == port and caps["session"] == args.session, status)
        overlays = args.session != "wayland"
        check(caps["effectIds"] == ([0, 1, 2, 3, 4, 5] if overlays else [0, 4]), caps)
        check(caps["globalShortcuts"] == overlays and caps["overlays"] == overlays, caps)
        check(caps["customMovies"] == (args.session == "macos"), caps)
        print("Resident and tray initialized:", caps, flush=True)
        rpc = request(port, "mcp", dict(jsonrpc="2.0", id=1, method="tools/call",
                                        params={"name": "snotice_get_status"}))
        check(rpc["result"]["structuredContent"]["body"]["capabilities"] == caps, rpc)
        request(port, "hooks/paused", {}, 409)
        rejected = subprocess.run([args.binary, "agent-hook", "codex", "paused"],
                                  input=b'{"hook_event_name":"PermissionRequest"}',
                                  capture_output=True, env=env, timeout=4)
        check(rejected.returncode == 0 and not rejected.stdout
              and b"delivery rejected" in rejected.stderr, rejected)
        request(port, "hooks/missing", {}, 422)
        request(port, "hooks/movie", {}, 422 if args.session == "macos" else 501)
        if args.native:
            request(port, "hooks/notice", {})
        if not overlays:
            request(port, "hooks/animation", {}, 501)
        elif args.overlay:
            event = dict(hook_event_name="Stop", cwd="/demo")
            for _ in range(2):
                result = subprocess.run([args.binary, "agent-hook", "codex", "--managed", "animation"],
                                        input=json.dumps(event).encode(),
                                        capture_output=True, env=env, timeout=4)
                check(result.returncode == 0 and not result.stdout and not result.stderr, result)
            time.sleep(2.5)
            if args.session == "x11":
                x11_overlay(port, proc.pid)
        duplicate = subprocess.run([args.binary], env=env, timeout=10,
                                   capture_output=True)
        check(duplicate.returncode == 1 and "无法锁定配置".encode() in duplicate.stderr,
              (duplicate.returncode, duplicate.stderr))
        panel(args.binary, env, config)
        check(request(port, "status")["startedAt"] == status["startedAt"], "Resident restarted")
        check(path.read_bytes() == original, "Configuration changed during smoke test")
        print("PASS: HTTP/MCP, trigger preflight, single instance, panel IPC and EOF")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("session", choices=["macos", "windows", "x11", "wayland"])
    parser.add_argument("--native", action="store_true", help="Send a system notification")
    parser.add_argument("--overlay", action="store_true", help="Play a built-in animation")
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args(), Path(tmp))
