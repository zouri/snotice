#!/usr/bin/env python3
"""Bridge Claude Code PreToolUse Bash approval requests into SNotice."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import urllib.error
import urllib.request
from typing import Any


def parse_json(text: str) -> Any:
    if not text.strip():
        return None
    return json.loads(text)


def safe_parse_json(text: str) -> Any:
    if not text.strip():
        return None
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        return text


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Send Claude Bash approval requests to SNotice and wait for the user's decision.",
    )
    parser.add_argument("--host", default="127.0.0.1", help="SNotice host")
    parser.add_argument("--port", type=int, default=8642, help="SNotice port")
    parser.add_argument("--timeout", type=float, default=3600.0, help="Request timeout in seconds")
    parser.add_argument(
        "--input-json",
        default="",
        help="Read raw Claude hook payload from this JSON string instead of stdin",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print the approval request payload without sending it",
    )
    return parser


def read_input_payload(args: argparse.Namespace) -> dict[str, Any]:
    raw_text = args.input_json.strip()
    if not raw_text and not sys.stdin.isatty():
        raw_text = sys.stdin.read().strip()

    if not raw_text:
        return {}

    parsed = parse_json(raw_text)
    if not isinstance(parsed, dict):
        raise ValueError("Hook input must be a JSON object.")
    return parsed


def first_string(*values: Any) -> str:
    for value in values:
        if isinstance(value, str) and value.strip():
            return value.strip()
    return ""


def stringify(value: Any) -> str:
    if isinstance(value, str):
        return value.strip()
    if value is None:
        return ""
    if isinstance(value, (dict, list)):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return str(value).strip()


def parse_tool_input(raw_payload: dict[str, Any]) -> dict[str, Any]:
    tool_input = raw_payload.get("tool_input")
    if isinstance(tool_input, dict):
        return tool_input
    return {}


def build_request_id(
    session_id: str,
    transcript_path: str,
    cwd: str,
    command: str,
) -> str:
    digest = hashlib.sha1(
        "::".join([session_id, transcript_path, cwd, command]).encode("utf-8")
    ).hexdigest()
    return f"claude-bash-{digest[:16]}"


def normalize_claude_bash_request(raw_payload: dict[str, Any]) -> dict[str, Any] | None:
    event_name = first_string(raw_payload.get("hook_event_name"))
    tool_name = first_string(raw_payload.get("tool_name"))
    if event_name != "PreToolUse" or tool_name != "Bash":
        return None

    tool_input = parse_tool_input(raw_payload)
    command = first_string(
        tool_input.get("command"),
        raw_payload.get("command"),
        raw_payload.get("message"),
    )
    cwd = first_string(
        tool_input.get("cwd"),
        raw_payload.get("cwd"),
        raw_payload.get("working_directory"),
    )
    session_id = first_string(raw_payload.get("session_id"), raw_payload.get("sessionId"))
    transcript_path = first_string(raw_payload.get("transcript_path"), raw_payload.get("transcriptPath"))

    request_id = build_request_id(session_id, transcript_path, cwd, command)
    return {
        "requestId": request_id,
        "agent": "claude",
        "toolName": "Bash",
        "command": command,
        "cwd": cwd,
        "title": "[Claude] 命令审批请求",
        "message": "Claude 需要你的确认后才能继续执行这条 Bash 命令。",
        "options": ["allow", "deny", "later"],
        "rawPayload": raw_payload,
    }


def call_api(
    base_url: str,
    timeout: float,
    payload: dict[str, Any],
) -> tuple[int, Any, str]:
    url = f"{base_url.rstrip('/')}/api/approval/request"
    data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    request = urllib.request.Request(
        url=url,
        data=data,
        method="POST",
        headers={
            "Accept": "application/json",
            "Content-Type": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            raw = response.read().decode("utf-8", errors="replace")
            return response.status, safe_parse_json(raw), raw
    except urllib.error.HTTPError as err:
        raw = err.read().decode("utf-8", errors="replace")
        return err.code, safe_parse_json(raw), raw


def permission_output(decision: str) -> str:
    return json.dumps({"permissionDecision": decision}, ensure_ascii=False)


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        raw_payload = read_input_payload(args)
        request_payload = normalize_claude_bash_request(raw_payload)
    except (ValueError, json.JSONDecodeError) as err:
        print(f"Input error: {err}", file=sys.stderr)
        return 2

    if request_payload is None:
        return 0

    if args.dry_run:
        print(json.dumps(request_payload, ensure_ascii=False, indent=2))
        return 0

    base_url = f"http://{args.host}:{args.port}"
    try:
        status, body, raw = call_api(base_url, args.timeout, request_payload)
    except urllib.error.URLError as err:
        print(f"Request failed: {err.reason}", file=sys.stderr)
        return 1

    if not isinstance(body, dict):
        print(f"Unexpected response: {raw}", file=sys.stderr)
        return 1

    decision = stringify(body.get("decision")).lower()
    if status == 200 and decision in {"allow", "deny"}:
        print(permission_output(decision))
        return 0

    print(json.dumps(body, ensure_ascii=False, indent=2), file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
