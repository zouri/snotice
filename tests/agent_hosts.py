"""Run real agent hosts with a local scripted model and a real SNotice resident."""

import http.client
import json
import os
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.startswith("/api/hooks/"):
            conn = http.client.HTTPConnection(
                "127.0.0.1", self.server.resident_port, timeout=46
            )
            headers = {
                k: v
                for k, v in self.headers.items()
                if k.lower().startswith("x-snotice-")
            }
            conn.request("POST", self.path, body, headers)
            response = conn.getresponse()
            data = response.read()
            conn.close()
            if self.server.probe:
                self.server.probe.log(
                    f"HTTP {response.status} source_pid={self.headers.get('X-SNotice-Source-Pid')} body={body.decode()} result={data.decode()}"
                )
            else:
                print(
                    "delivery",
                    response.status,
                    body.decode(),
                    data.decode(),
                    flush=True,
                )
            self.server.events.append(
                (response.status, json.loads(body), json.loads(data))
            )
            try:
                self.send_response(response.status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                # The adapter may already have timed out during first-time authorization.
                if self.server.probe:
                    self.server.probe.log(
                        "投递完成前 Hook 已断开，首次通知授权后请重试。"
                    )
            return
        req = json.loads(body)

        tools = [t.get("function", t).get("name") for t in req.get("tools", [])]

        delta = {"role": "assistant", "content": "done"}
        finish = "stop"
        tool_done = any(
            m["role"] == "tool" or "tool_result" in str(m["content"])
            for m in req["messages"]
        )
        if (
            self.server.native
            and tool_done
            and "permission.rejected" in str(req["messages"])
        ):
            # Leave time to inspect the permission banner before the next notification.
            time.sleep(5)
        if tools and not tool_done:
            tool = next((t for t in tools if t in ("bash", "shell")), None)
            if tool:
                args = dict(
                    command="cat sample.txt > result.txt && cat result.txt",
                    description="Read the test file",
                )
                delta = dict(
                    role="assistant",
                    tool_calls=[
                        dict(
                            index=0,
                            id="call_1",
                            type="function",
                            function=dict(name=tool, arguments=json.dumps(args)),
                        )
                    ],
                )
                finish = "tool_calls"
        if tool_done and "receipt-729" in str(req["messages"]):
            self.server.read_ok.set()
        chunk = dict(
            id="chatcmpl-42",
            object="chat.completion.chunk",
            created=int(time.time()),
            model=req["model"],
        )
        stream = ""
        for d, f in [(delta, None), ({}, finish)]:
            chunk["choices"] = [dict(index=0, delta=d, finish_reason=f)]
            stream += "data: " + json.dumps(chunk) + "\n\n"
        data = (stream + "data: [DONE]\n\n").encode()
        if self.path.endswith("/messages"):
            parts = []

            def emit(kind, **kwargs):
                parts.append(
                    f"event: {kind}\ndata: "
                    + json.dumps(dict(type=kind, **kwargs))
                    + "\n\n"
                )

            emit(
                "message_start",
                message=dict(
                    id="msg_1",
                    type="message",
                    role="assistant",
                    model=req["model"],
                    content=[],
                    stop_reason=None,
                    stop_sequence=None,
                    usage=dict(input_tokens=10, output_tokens=0),
                ),
            )
            if finish == "tool_calls":
                block = dict(type="tool_use", id="call_1", name=tool, input={})
                change = dict(type="input_json_delta", partial_json=json.dumps(args))
            else:
                block = dict(type="text", text="")
                change = dict(type="text_delta", text="done")
            emit("content_block_start", index=0, content_block=block)
            emit("content_block_delta", index=0, delta=change)
            emit("content_block_stop", index=0)
            emit(
                "message_delta",
                delta=dict(
                    stop_reason="tool_use" if finish == "tool_calls" else "end_turn",
                    stop_sequence=None,
                ),
                usage=dict(output_tokens=10),
            )
            emit("message_stop")
            data = "".join(parts).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def run(root, host, server, binary):
    native, port, resident_port = (
        server.native,
        server.server_port,
        server.resident_port,
    )
    probe, events, read_ok = server.probe, server.events, server.read_ok
    simulated = probe and not probe.real
    work = root / "demo"
    work.mkdir()
    (work / "sample.txt").write_text("receipt-729")
    env = {
        k: os.environ[k] for k in ("PATH", "LANG", "USER", "TMPDIR") if k in os.environ
    }
    env.update(
        HOME=str(root),
        XDG_CONFIG_HOME=str(root / ".config"),
        XDG_DATA_HOME=str(root / "data"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_STATE_HOME=str(root / "state"),
        SNOTICE_CONFIG=str(root / "config.json"),
        SNOTICE_BIND=f"127.0.0.1:{port}",
    )
    if native:
        env["SNOTICE_TEST_NATIVE"] = "1"
    url = f"http://127.0.0.1:{port}/v1"
    rules = {
        "session.execution.succeeded": "opencode_turn_" + "1" * 32,
        "permission.asked": "opencode_auth_" + "2" * 32,
    }
    dsh_id = "dsh_turn_" + "3" * 32
    fields = [[k, "sample", True] for k in ("agent", "project", "event", "message")]
    hooks = [
        dict(
            id=i,
            name=i,
            enabled=True,
            type=0,
            fields=fields,
            fx=[0] if native else [3],
            body="{message}" if native else "{agent}: {message}",
            cfg={
                "title": probe.title if probe else "{agent} · {project}",
                "seconds": 10,
            }
            if native
            else {"barrageTime": 2},
        )
        for i in [*rules.values(), dsh_id]
    ]
    Path(env["SNOTICE_CONFIG"]).write_text(
        json.dumps(
            dict(bind=f"127.0.0.1:{port}", allow="127.0.0.1", httpOn=True,
                 terminalPreciseJump=probe is not None, hooks=hooks)
        )
    )
    proc = subprocess.Popen(
        [binary],
        cwd=root,
        env={**env, "SNOTICE_BIND": f"127.0.0.1:{resident_port}"},
        stderr=subprocess.PIPE if probe else None,
        text=True,
    )
    reader = None
    try:
        if probe:
            reader = threading.Thread(
                target=probe.listen, args=(proc.stderr,), daemon=True
            )
            reader.start()
            probe.log(f"resident_pid={proc.pid} listener={resident_port} relay={port}")
        for _ in range(100):
            assert proc.poll() is None
            try:
                socket.create_connection(("127.0.0.1", resident_port), 0.2).close()
                break
            except OSError:
                time.sleep(0.05)
        else:
            raise TimeoutError("SNotice listener not ready")
        payload = None
        if simulated:
            name = "Stop" if host == "dsh" else "session.execution.succeeded"
            cmd = [
                binary,
                "agent-hook",
                "deepseek-harness" if host == "dsh" else "opencode",
                "--managed",
                dsh_id if host == "dsh" else rules[name],
            ]
            payload = json.dumps({"hook_event_name": name, "cwd": str(work)})
        elif host.startswith("opencode"):
            cfg = root / ".config/opencode"
            (cfg / "plugins").mkdir(parents=True, exist_ok=True)
            source = Path("src/agent/opencode.js").read_text()
            (cfg / "plugins/snotice.js").write_text(
                "const snotice = "
                + json.dumps(dict(exe=binary, rules=rules))
                + ";\n"
                + source
            )
            provider = dict(
                package="@opencode/ai/providers/openai-compatible",
                settings=dict(baseURL=url, apiKey="local"),
                models={"demo": {"name": "demo"}},
            )
            (cfg / "opencode.json").write_text(
                json.dumps(
                    dict(
                        permissions=[
                            dict(
                                action="shell",
                                resource="*",
                                effect="ask" if host.endswith("ask") else "allow",
                            )
                        ],
                        providers={"local": provider},
                        model="local/demo",
                    )
                )
            )
            cmd = [
                shutil.which("opencode"),
                "run",
                "--standalone",
                "--print-logs",
                "--model",
                "local/demo",
                "Read sample.txt using bash",
            ]
        elif host == "dsh":
            env.update(
                DSH_HOME=str(root / ".dsh"),
                DEEPSEEK_API_KEY="local",
                DEEPSEEK_BASE_URL=url,
            )
            profile = root / ".dsh/profiles/headless"
            profile.mkdir(parents=True)
            dsh = os.environ.get("DSH_BIN") or shutil.which("dsh")
            modules = next(
                p for p in Path(dsh).resolve().parents if p.name == "node_modules"
            )
            assert (modules / "@deepseek-ai/dsh-hooks-codex").is_dir()
            (profile / "node_modules").symlink_to(modules)
            config = root / "deepseek-harness-hooks.json"
            command = (
                f"{shlex.quote(binary)} agent-hook deepseek-harness --managed {dsh_id}"
            )
            config.write_text(
                json.dumps(
                    dict(
                        hooks=dict(
                            Stop=[
                                dict(
                                    hooks=[
                                        dict(type="command", command=command, timeout=3)
                                    ]
                                )
                            ]
                        )
                    )
                )
            )
            patch = profile / "cordis.patch.yml"
            patch.write_text(
                Path("src/agent/deepseek.patch.yml")
                .read_text()
                .format(json.dumps(str(config)))
            )
            cmd = [dsh, "headless", "Read sample.txt using bash"]
        result = subprocess.run(
            cmd,
            cwd=work,
            env=env,
            capture_output=True,
            text=True,
            input=payload,
            stdin=None if simulated else subprocess.DEVNULL,
            timeout=25,
            check=False,
        )
        if probe:
            probe.log(
                f"host_exit={result.returncode} file_operation={read_ok.is_set() if not simulated else 'n/a'}"
            )
            if result.returncode or simulated and result.stderr:
                print(result.stderr[-1200:], file=sys.stderr)
            if result.returncode == 0:
                probe.observe()
        else:
            print(host, result.stdout.strip(), "file operation:", read_ok.is_set())
            time.sleep(int(os.environ.get("SNOTICE_TEST_WAIT", "12")) if native else 1)
        assert result.returncode == 0, result.stderr[-1500:]
        if host == "opencode-ask":
            assert not read_ok.is_set() and not (work / "result.txt").exists()
            expected = [
                ("permission_request", rules["permission.asked"]),
                ("turn_end", rules["session.execution.succeeded"]),
            ]
        else:
            assert simulated or (
                read_ok.is_set() and (work / "result.txt").read_text() == "receipt-729"
            ), result.stderr[-1200:]
            expected = [
                (
                    "turn_end",
                    dsh_id if host == "dsh" else rules["session.execution.succeeded"],
                )
            ]
        assert len(events) == len(expected), events
        for (code, body, response), (kind, trigger) in zip(events, expected):
            assert code == 200 and response == dict(success=True, id=trigger), response
            assert body == dict(
                agent="DeepSeek Harness" if host == "dsh" else "OpenCode",
                project="demo",
                event=kind,
                message="本轮执行结束" if kind == "turn_end" else "正在等待授权",
            ), body
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        if reader:
            reader.join(timeout=2)
            proc.stderr.close()


def run_case(host, native, probe=None):
    os.chdir(Path(__file__).resolve().parents[1])
    binary = str(
        Path(
            "dist/SNotice.app/Contents/MacOS/snotice"
            if native
            else "target/debug/snotice"
        ).resolve()
    )
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        resident_port = sock.getsockname()[1]
    with (
        tempfile.TemporaryDirectory(dir="/tmp") as tmp,
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server,
    ):
        server.resident_port = resident_port
        server.probe = probe
        server.native = native
        server.events = []
        server.read_ok = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(Path(tmp).resolve(), host, server, binary)
        finally:
            server.shutdown()


if __name__ == "__main__":
    if not __debug__ or sys.argv[1:] not in (["opencode"], ["opencode-ask"], ["dsh"]):
        raise SystemExit(
            "Run without -O: python3 tests/agent_hosts.py opencode|opencode-ask|dsh"
        )
    run_case(sys.argv[1], os.environ.get("SNOTICE_TEST_NATIVE") == "1")
