#!/usr/bin/env python3
"""Unified SNotice CLI for hooks, notifications, and approvals."""

from __future__ import annotations

import argparse
import pathlib
import sys
from typing import Sequence

SCRIPT_DIR = pathlib.Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import agent_approval
import agent_notify
import install_agent_hooks


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="SNotice unified CLI for hook installation, notifications, and approvals.",
    )
    subparsers = parser.add_subparsers(dest="command")

    subparsers.add_parser(
        "notify",
        help="Forward an agent event into SNotice notifications.",
    )
    subparsers.add_parser(
        "approval",
        help="Send a Claude Bash approval request to SNotice and wait for a decision.",
    )
    subparsers.add_parser(
        "install-hooks",
        help="Install SNotice hook integrations for supported agents.",
    )
    subparsers.add_parser(
        "uninstall-hooks",
        help="Remove managed SNotice hook integrations.",
    )
    subparsers.add_parser(
        "hooks-status",
        help="Check whether managed SNotice hook integrations are installed.",
    )
    return parser


def normalize_args(argv: Sequence[str]) -> list[str]:
    args = list(argv)
    if not args:
        return args

    first = args[0]
    if first in {"notify", "approval", "install-hooks", "uninstall-hooks", "hooks-status"}:
        return args

    # Backward compatibility: `snotice --agent claude ...` behaved like notify.
    if first.startswith("-"):
        return ["notify", *args]

    # Backward compatibility for earlier installer verbs.
    aliases = {
        "install": "install-hooks",
        "uninstall": "uninstall-hooks",
        "status": "hooks-status",
    }
    if first in aliases:
        return [aliases[first], *args[1:]]

    return args


def main(argv: Sequence[str] | None = None) -> int:
    raw_args = list(argv) if argv is not None else sys.argv[1:]
    normalized_args = normalize_args(raw_args)

    if not normalized_args:
        build_parser().print_help()
        return 1

    command = normalized_args[0]
    rest = normalized_args[1:]

    if command == "notify":
        return agent_notify.main(rest)
    if command == "approval":
        return agent_approval.main(rest)
    if command == "install-hooks":
        return install_agent_hooks.main(["install", *rest])
    if command == "uninstall-hooks":
        return install_agent_hooks.main(["uninstall", *rest])
    if command == "hooks-status":
        return install_agent_hooks.main(["status", *rest])

    build_parser().print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
