"""Check that managed notification hooks always leave approval to real Codex."""

import json
import os
from pathlib import Path
import shlex
import socket
import subprocess
import tempfile
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Provider(BaseHTTPRequestHandler):
    """Only model generation is simulated. Codex owns execution, policy and hooks."""

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["content-length"])))
        assert self.path == "/v1/responses"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def emit(event, **values):
            data = json.dumps(dict(type=event, **values))
            self.wfile.write(f"event: {event}\ndata: {data}\n\n".encode())

        self.server.calls += 1
        rid = f"resp_{self.server.calls}"
        emit("response.created", response=dict(id=rid))
        if self.server.calls == 1:
            assert any(t.get("name") == "exec_command" for t in request["tools"])
            args = dict(cmd=f"/usr/bin/touch {self.server.marker}",
                        sandbox_permissions="require_escalated",
                        justification="SNotice test: create one temporary marker")
            item = dict(type="function_call", call_id="call_1", id="fc_1",
                        name="exec_command", arguments=json.dumps(args))
        else:
            item = dict(type="message", role="assistant", id="msg_1",
                        content=[dict(type="output_text", text="done")])
        emit("response.output_item.done", item=item, output_index=0)
        emit("response.completed", response=dict(id=rid, status="completed", output=[item]))

    def log_message(self, *args):
        pass


@contextmanager
def process(args, cwd, env):
    with subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as proc:
        timer = threading.Timer(130, proc.kill)
        timer.start()
        try:
            yield proc
        finally:
            timer.cancel()
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    proc.kill()


def send(proc, **msg):
    proc.stdin.write(json.dumps(msg) + "\n")
    proc.stdin.flush()


def receive(proc):
    line = proc.stdout.readline()
    if not line:
        raise RuntimeError("Codex exited or timed out")
    event = json.loads(line)
    if "error" in event:
        raise RuntimeError(event["error"])
    return event


def call(proc, mid, method, **params):
    send(proc, method=method, params=params, id=mid)
    while True:
        event = receive(proc)
        if event.get("id") == mid:
            return event["result"]


def hook(proc, work, command):
    call(proc, 1, "initialize", clientInfo=dict(name="snotice-test", version="1.0.0"),
         capabilities=dict(experimentalApi=True))
    send(proc, method="initialized", params={})
    entry = call(proc, 2, "hooks/list", cwds=[str(work)])["data"][0]
    [metadata] = entry["hooks"]
    assert metadata["command"] == command and metadata["eventName"] == ("stop" if stop_test else "permissionRequest")
    return metadata


def exercise(proc, work):
    thread = call(proc, 3, "thread/start", cwd=str(work), approvalPolicy="on-request",
                  approvalsReviewer="user", sandbox="read-only", ephemeral=True)["thread"]["id"]
    call(proc, 4, "turn/start", threadId=thread,
         input=[dict(type="text", text="Test one temporary marker.", text_elements=[])])
    native, hooks, commands = 0, [], []
    start = time.monotonic()
    while True:
        event = receive(proc)
        method, params = event["method"], event["params"]
        if method == "hook/completed":
            hooks.append(params["run"])
        elif "id" in event:
            assert method == "item/commandExecution/requestApproval", method
            native += 1
            assert not (work / "marker").exists()
            send(proc, id=event["id"], result=dict(decision="decline"))
        elif method == "item/completed" and params["item"]["type"] == "commandExecution":
            commands.append(params["item"]["status"])
        elif method == "turn/completed":
            assert params["turn"]["status"] == "completed", params
            break
    [run] = hooks
    assert run["eventName"] == ("stop" if stop_test else "permissionRequest") and run["executionMode"] == "sync"
    assert run["status"] == "completed" and run["durationMs"] < 3000, run
    assert native == 1 and commands == ["declined"], (native, commands)
    assert not (work / "marker").exists()
    print(f"native approval received in {time.monotonic()-start:.2f}s; no command executed")
    return run["durationMs"]


def run(root, provider, binary):
    home, work = root / "codex", root / "work"
    home.mkdir()
    work.mkdir()
    provider.marker = work / "marker"
    provider.calls = 0
    env = {k: os.environ[k] for k in ("PATH", "LANG", "TMPDIR", "USER", "HOME") if k in os.environ}
    env.update(CODEX_HOME=str(home), SNOTICE_CONFIG=str(root / "config.json"),
               SHELL="/bin/sh")
    config = f'''
model = "gpt-5.4"
model_provider = "test-local"
[model_providers.test-local]
name = "local"
base_url = "http://127.0.0.1:{provider.server_port}/v1"
wire_api = "responses"
requires_openai_auth = false
[projects."{work}"]
trust_level = "trusted"
'''
    trigger = ("codex_turn_" if stop_test else "codex_auth_") + "1"*32
    command = f"{shlex.quote(str(binary))} agent-hook codex --managed {trigger}"
    handler = dict(type="command", command=command, timeout=3)
    (home / "hooks.json").write_text(json.dumps(dict(hooks={("Stop" if stop_test else "PermissionRequest"): [dict(hooks=[handler])]})))
    (home / "config.toml").write_text(config)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    rule = dict(id=trigger, type=0, name="test", enabled=True, fields=[], fx=[1], body="test", cfg={})
    if native_test:
        env["SNOTICE_TEST_NATIVE"] = "1"
        rule.update(fields=[["project","sample",True],["message","sample",True]],
                    fx=[0], body="{message}", cfg=dict(title="Codex · {project}",seconds=10))
    (root / "config.json").write_text(json.dumps(dict(bind=f"127.0.0.1:{port}", allow="127.0.0.1",
                                                    httpOn=True, codexJump=True, hooks=[rule])))
    cli = ["codex", "app-server", "--stdio"]
    with process(cli, work, env) as proc:
        meta = hook(proc, work, command)
    trust = f'\n[hooks.state.{json.dumps(meta["key"])}]\ntrusted_hash = "{meta["currentHash"]}"\n'
    (home / "config.toml").write_text(config + trust)
    with process([binary], root, env) as sn:
        deadline = time.monotonic() + 10
        while True:
            assert sn.poll() is None and time.monotonic() < deadline
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1):
                    break
            except ConnectionRefusedError:
                time.sleep(0.05)
        with process(cli, work, env) as proc:
            assert hook(proc, work, command)["trustStatus"] == "trusted"
            exercise(proc, work)
        if native_test:
            time.sleep(12)
    if not native_test:
        # Leave the request unanswered. A real permission hook must still yield to Codex.
        provider.calls = 0
        with socket.socket() as stalled:
            stalled.bind(("127.0.0.1", 0))
            stalled.listen()
            path = root / "config.json"
            settings = json.loads(path.read_text())
            settings["bind"] = f"127.0.0.1:{stalled.getsockname()[1]}"
            path.write_text(json.dumps(settings))
            with process(cli, work, env) as proc:
                assert hook(proc, work, command)["trustStatus"] == "trusted"
                elapsed = exercise(proc, work)
            stalled.settimeout(1)
            connection, _ = stalled.accept()
            with connection:
                connection.settimeout(1)
                assert connection.makefile("rb").readline() == f"POST /api/hooks/{trigger} HTTP/1.1\r\n".encode()
            assert elapsed < 1000, elapsed
            print(f"Unresponsive receiver: Codex hook completed in {elapsed} ms")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions must be enabled")
    subprocess.run(["codex", "--version"], check=True)
    native_test = os.environ.get("SNOTICE_TEST_NATIVE") == "1"
    stop_test = native_test and os.environ.get("SNOTICE_TEST_STOP") == "1"
    if native_test:
        app = str(Path("dist/SNotice.app/Contents/MacOS/snotice").resolve())
    else:
        build = subprocess.check_output(["cargo", "build", "--locked", "-p", "snotice",
                                         "--message-format=json"], text=True)
        [app] = [m["executable"] for m in map(json.loads, build.splitlines())
                 if m.get("executable") and m["target"]["name"] == "snotice"]
    with ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        with tempfile.TemporaryDirectory(dir="/tmp") as temp:
            run(Path(temp).resolve(), server, app)
        server.shutdown()
