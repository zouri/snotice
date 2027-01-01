"""Exercise the short-lived CLI against a private loopback receiver, without a desktop."""

import json
import os
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


class Receiver(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.events.append((self.path, self.headers["X-SNotice-Agent"],
                                   self.headers["X-SNotice-Event"], data))
        self.send_response_only(200)
        self.send_header("Content-Length", "0")
        self.end_headers()


def run(binary, server, path):
    cases = [
        ("codex", "Codex", "Stop", "codex_turn_", "turn_end"),
        ("codex", "Codex", "PermissionRequest", "codex_auth_", "permission_request"),
        ("opencode", "OpenCode", "session.execution.succeeded", "opencode_turn_", "turn_end"),
        ("opencode", "OpenCode", "permission.asked", "opencode_auth_", "permission_request"),
        ("deepseek-harness", "DeepSeek Harness", "Stop", "dsh_turn_", "turn_end"),
    ]
    fields = [[key, "sample", True] for key in ("agent", "project", "event", "message")]
    hooks = [dict(id=prefix + "1"*32, type=0, name=prefix, fields=fields, enabled=True,
                  fx=[0], body="{message}", cfg={}) for _, _, _, prefix, _ in cases]
    path.write_text(json.dumps(dict(bind=f"127.0.0.1:{server.server_port}", httpOn=True,
                                    allow="127.0.0.1", hooks=hooks)))

    def send(agent, name, trigger):
        result = subprocess.run(
            [binary, "agent-hook", agent, "--managed", trigger],
            input=json.dumps(dict(hook_event_name=name, cwd="/private/demo",
                                  session_id="secret", tool_input="secret")),
            text=True, capture_output=True, timeout=5, env=dict(os.environ, SNOTICE_CONFIG=str(path)))
        assert not result.stdout and "secret" not in result.stderr, result
        return result

    for agent, label, name, prefix, kind in cases:
        trigger = prefix + "1"*32
        result = send(agent, name, trigger)
        assert not result.stderr and result.returncode == 0, result
        message = "本轮执行结束" if kind == "turn_end" else "正在等待授权"
        assert server.events.pop() == (f"/api/hooks/{trigger}", agent, kind,
                                       dict(agent=label, project="demo", event=kind, message=message))
    send("deepseek-harness", "PermissionRequest", hooks[-1]["id"])
    send("opencode", "permission.asked", hooks[0]["id"])
    assert not server.events


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as root, HTTPServer(("127.0.0.1", 0), Receiver) as server:
        server.events = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(sys.argv[1], server, Path(root) / "config.json")
        finally:
            server.shutdown()
