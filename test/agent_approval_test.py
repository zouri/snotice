from __future__ import annotations

import importlib.util
import json
import pathlib
import unittest


def load_module():
    root = pathlib.Path(__file__).resolve().parent.parent
    module_path = root / "scripts" / "agent_approval.py"
    spec = importlib.util.spec_from_file_location("agent_approval", module_path)
    if spec is None or spec.loader is None:
        raise RuntimeError("Failed to load scripts/agent_approval.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


agent_approval = load_module()


class AgentApprovalTest(unittest.TestCase):
    def test_normalizes_claude_pretooluse_bash_request(self) -> None:
        payload = {
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "cwd": "/tmp/demo",
            "session_id": "claude-session",
            "tool_input": {
                "command": "flutter test",
                "cwd": "/tmp/demo",
            },
        }

        request = agent_approval.normalize_claude_bash_request(payload)

        self.assertIsNotNone(request)
        assert request is not None
        self.assertEqual(request["agent"], "claude")
        self.assertEqual(request["toolName"], "Bash")
        self.assertEqual(request["command"], "flutter test")
        self.assertEqual(request["cwd"], "/tmp/demo")
        self.assertEqual(request["options"], ["allow", "deny", "later"])

    def test_ignores_non_pretooluse_events(self) -> None:
        request = agent_approval.normalize_claude_bash_request(
            {"hook_event_name": "Notification", "tool_name": "Bash"}
        )

        self.assertIsNone(request)

    def test_permission_output_matches_claude_shape(self) -> None:
        output = agent_approval.permission_output("allow")
        self.assertEqual(
            json.loads(output),
            {"permissionDecision": "allow"},
        )


if __name__ == "__main__":
    unittest.main()
