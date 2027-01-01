import { Plugin } from "@opencode/plugin";
import { spawnSync } from "node:child_process";

async function watch(ctx, signal) {
  const types = Object.keys(snotice.rules);
  for await (const event of ctx.event.subscribe({ types, signal })) {
    const id = snotice.rules[event.type];
    if (!id) continue;
    try {
      const session = await ctx.session.get({ sessionID: event.data.sessionID });
      const { directory, workspaceID } = event.location ?? session.location;
      if (signal.aborted || directory !== ctx.location.directory ||
          workspaceID !== ctx.location.workspaceID) continue;
      if (session.parentID && event.type === "session.execution.succeeded") continue;
      // Standalone OpenCode terminates outstanding children on the final event.
      spawnSync(snotice.exe, ["agent-hook", "opencode", "--managed", id], {
        input: JSON.stringify({ hook_event_name: event.type, cwd: directory }),
        stdio: ["pipe", "ignore", "ignore"], windowsHide: true, timeout: 2000,
      });
    } catch {
      // A removed session or unavailable notifier must not interrupt the agent.
    }
  }
}

export default Plugin.define({
  id: "snotice",
  setup(ctx) {
    const controller = new AbortController();
    watch(ctx, controller.signal).catch(() => {
      if (!controller.signal.aborted) console.warn("SNotice: event subscription stopped");
    });
    return () => controller.abort();
  },
});
