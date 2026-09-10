# Claude Code -> SNotice

This setup uses Claude Code hooks to forward local events into SNotice.

## Prerequisites

1. Start SNotice and confirm it responds:

   ```bash
   curl http://127.0.0.1:8642/api/status
   ```

2. Verify the unified CLI:

   ```bash
   python3 /Users/sun/Src/snotice_new/scripts/snotice.py notify --agent claude \
     --dry-run \
     --input-json '{"hook_event_name":"Notification","message":"Permission required"}'
   ```

## One-command install

```bash
python3 /Users/sun/Src/snotice_new/scripts/snotice.py install-hooks --agent claude
```

## Suggested hook config

Put this in `~/.claude/settings.json` or project-local `.claude/settings.json`.

```json
{
  "hooks": {
    "Notification": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "snotice notify --agent claude"
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "snotice notify --agent claude"
          }
        ]
      }
    ],
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "snotice approval --agent claude",
            "timeout": 3600
          }
        ]
      }
    ]
  }
}
```

## Recommended event policy

- `Notification`: good for permission prompts and attention-needed moments.
- `Stop`: good for final task completion.
- `PreToolUse` with `matcher=Bash`: blocks until SNotice returns `allow` or `deny`.

## Notes

- Claude Code sends hook payloads as JSON. The adapter reads stdin directly.
- The adapter stores Claude metadata under SNotice `payload`, including
  `sessionId`, `cwd`, and `transcriptPath` when present.
- Use `python3 /Users/sun/Src/snotice_new/scripts/snotice.py hooks-status --agent claude`
  to verify the current install.
