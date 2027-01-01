#!/usr/bin/env python3
"""Manual macOS terminal return checks using the packaged SNotice binary."""

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime
from pathlib import Path

from agent_hosts import run_case

ROOT = Path(__file__).resolve().parents[1]
HOSTS = {"opencode": "OpenCode", "dsh": "DeepSeek Harness"}
CASES = {
    "window": "另一个窗口",
    "tab": "同一窗口的其他标签页",
    "pane": "同一标签页的其他分屏",
}
RESULTS = {
    "y": "准确返回",
    "w": "窗口错误",
    "t": "标签页错误",
    "p": "分屏错误",
    "n": "未见通知",
    "c": "点击无反应",
    "s": "跳过",
    "r": "重试",
}


def choose(prompt, keys):
    while True:
        key = input(prompt).strip().lower()
        if key == "q":
            raise KeyboardInterrupt
        if key in keys:
            return key
        print("请输入列出的选项，或 q 退出。")


class Probe:
    def __init__(self, log, real, label):
        self.log = log
        self.real = real
        self.title = "{agent} · " + label
        self.lines = []
        self.result = None

    def listen(self, stream):
        for line in stream:
            if "SNotice:" in line or "SNotice listening" in line:
                message = line.split("SNotice:", 1)[-1].strip()
                self.lines.append(message)
                self.log(message)

    def observe(self):
        print("\n只在原来的测试位置输入结果。若未返回，请手动切回来再输入。")
        print("  ".join(f"{k} {v}" for k, v in RESULTS.items()))
        self.result = choose("实际表现 > ", RESULTS)
        # AppKit checks the frontmost app 500 ms after processing a click.
        time.sleep(0.7)
        trace = "\n".join(self.lines)
        self.log("人工观察：" + RESULTS[self.result])
        if self.result == "s":
            return
        if (
            "device=" in trace
            and f"device={os.ttyname(sys.stdin.fileno())}\n" not in trace + "\n"
        ):
            self.log(
                "检测到的 TTY 与启动脚本的终端不一致，请检查是否通过复用器或共享服务运行。"
            )
        if "authorized=false" in trace or "alerts=false" in trace:
            self.log("检查系统设置 → 通知 → SNotice，确认允许横幅。")
        if "terminal resolved=false" in trace:
            self.log(
                "未识别图形终端祖先；请直接在本机终端运行，避免 tmux、SSH 或后台服务。"
            )
        if "clicked," not in trace:
            self.log(
                "未收到点击回调。请点击通知正文而非关闭按钮，检查专注模式和旧版常驻实例。"
            )
        if "(-1743)" in trace:
            self.log(
                "自动化权限被拒绝：在系统设置 → 隐私与安全性 → 自动化中检查 SNotice。"
            )
        if "(-1712)" in trace:
            self.log("终端响应超时。首次授权后请重试。")
        if "exact=false" in trace:
            self.log("只尝试激活应用，未选中匹配的终端设备。")
        if self.result == "y" and "active=true exact=true" not in trace:
            self.log("注意：人工观察成功，但没有同时确认应用置前和脚本命中。")


def main():
    parser = argparse.ArgumentParser(description="在当前终端逐项测试 SNotice 通知跳转")
    parser.add_argument("--agent", choices=HOSTS, help="只测指定来源")
    parser.add_argument("--case", choices=CASES, help="只测指定场景")
    parser.add_argument(
        "--delay", type=int, default=5, help="切换位置的准备秒数，默认 5"
    )
    parser.add_argument(
        "--real",
        action="store_true",
        help="实际运行 CLI 和本地脚本化模型，默认直接模拟 Hook 输入",
    )
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__ or not sys.stdin.isatty():
        parser.error("请在 macOS 本机终端中用 python3 运行，不要使用 -O 或管道。")
    if not 0 <= args.delay <= 60:
        parser.error("--delay 范围为 0 到 60 秒")
    terminal = os.getenv("TERM_PROGRAM", "unknown")
    cases = [args.case] if args.case else list(CASES)
    if terminal == "Apple_Terminal" and "pane" in cases:
        cases.remove("pane")
        print("Apple Terminal 不提供独立 TTY 分屏，跳过分屏测试。")
    if not cases:
        return 0
    hosts = [args.agent] if args.agent else list(HOSTS)
    app = ROOT / "dist/SNotice.app/Contents/MacOS/snotice"
    if not os.access(app, os.X_OK):
        print("未找到打包应用，正在运行 sh package.sh …")
        subprocess.run(["sh", "package.sh"], cwd=ROOT, check=True)
    if args.real:
        if "opencode" in hosts and not shutil.which("opencode"):
            parser.error("未找到 opencode；请安装后重试或去掉 --real。")
        if "dsh" in hosts:
            exe = shutil.which(os.getenv("DSH_BIN", "dsh"))
            if not exe or not any(
                p.name == "node_modules"
                and (p / "@deepseek-ai/dsh-hooks-codex").is_dir()
                for p in Path(exe).resolve().parents
            ):
                parser.error(
                    "请用 DSH_BIN 指向和 dsh-hooks-codex 安装在一起的 dsh，或去掉 --real。"
                )
            os.environ["DSH_BIN"] = str(Path(exe).absolute())
    directory = Path.home() / "Library/Logs/SNotice"
    directory.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    tty = os.ttyname(sys.stdin.fileno())
    results = []
    with tempfile.NamedTemporaryFile(
        mode="w",
        encoding="utf-8",
        prefix=f"jump-{stamp}-",
        suffix=".log",
        dir=directory,
        delete=False,
        buffering=1,
    ) as out:

        def log(message):
            line = f"{datetime.now().isoformat(timespec='milliseconds')} {message}"
            print(line, file=out)
            print(line, flush=True)

        print(f"日志：{out.name}")
        log(
            f"macOS={platform.mac_ver()[0]} arch={platform.machine()} terminal={terminal} "
            f"version={os.getenv('TERM_PROGRAM_VERSION', '?')} tty={tty} pid={os.getpid()} "
            f"tmux={'TMUX' in os.environ} ssh={'SSH_CONNECTION' in os.environ}"
        )
        log(
            f"mode={'real-host' if args.real else 'hook-input'} app_mtime={datetime.fromtimestamp(app.stat().st_mtime)}"
        )
        print("请先准备另一个窗口、标签页和可用的分屏，保留当前测试位置。")
        print(
            "每次按回车后切到指定位置，点击 10 秒内出现的通知正文。首次授权后可按 r 重试。"
        )
        interrupted = False
        try:
            for host in hosts:
                for case in cases:
                    label = f"{case} · {Path(tty).name}"
                    while True:
                        log(f"=== {HOSTS[host]} / {label} ===")
                        key = choose(
                            f"回车开始，随后请在 {args.delay} 秒内切到{CASES[case]}；s 跳过 / q 退出 > ",
                            ("", "s"),
                        )
                        if key == "s":
                            result = RESULTS[key]
                            break
                        time.sleep(args.delay)
                        probe = Probe(log, args.real, label)
                        try:
                            run_case(host, True, probe)
                        except (
                            AssertionError,
                            OSError,
                            subprocess.SubprocessError,
                            ValueError,
                        ) as error:
                            log(f"测试异常：{type(error).__name__} {str(error)[:240]}")
                            if (
                                choose("r 重试 / 回车记录异常并继续 > ", ("r", ""))
                                == "r"
                            ):
                                continue
                            result = "测试异常"
                            break
                        if probe.result != "r":
                            result = RESULTS[probe.result]
                            break
                    results.append((host, case, result))
        except (KeyboardInterrupt, EOFError):
            interrupted = True
        log("=== 人工验收汇总 ===")
        for host, case, result in results:
            log(f"{HOSTS[host]} / {case}: {result}")
        print(f"诊断日志：{out.name}")
        if interrupted:
            return 130
        return int(any(result != RESULTS["y"] for _, _, result in results))


if __name__ == "__main__":
    sys.exit(main())
