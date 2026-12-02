import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

test("the protocol probe requires a matching tool_result before reporting success", () => {
  const dir = mkdtempSync(join(tmpdir(), "claudee-probe-test-"));
  try {
    for (const [resultId, expected] of [[null, 1], ["unrelated", 1], ["read-1", 0]]) {
      const frames = [
        { type: "control_response", response: { request_id: "claudee-probe-init", subtype: "success" } },
        { type: "stream_event", event: { type: "content_block_delta", delta: { type: "text_delta", text: "ok" } } },
        { type: "assistant", message: { content: [{ type: "tool_use", id: "read-1", name: "Read" }] } },
        ...(resultId ? [{ type: "user", message: { content: [{ type: "tool_result", tool_use_id: resultId }] } }] : []),
        { type: "result", subtype: "success" },
      ];
      const fixture = join(dir, "sidecar");
      writeFileSync(fixture, "#!/bin/sh\n[ \"$CLAUDETTE_FORWARD_CLAUDE_ENV\" = false ] && [ \"$CLAUDETTE_FORWARD_ENV\" = , ] && [ \"$CLAUDETTE_BROWSER\" = none ] || exit 80\ncat <<'FRAMES'\n" + frames.map(f => JSON.stringify(f)).join("\n") + "\nFRAMES\ncat >/dev/null\n", { mode: 0o700 });
      const run = spawnSync(process.execPath, [resolve("scripts/probe-claudette.mjs"), fixture, dir], {
        env: { ...process.env, CLAUDETTE_HOST: "mock", CLAUDETTE_FORWARD_CLAUDE_ENV: "true", CLAUDEE_PROBE_ISOLATED: "1" }, timeout: 5000, encoding: "utf8",
      });
      assert.equal(run.status, expected, run.stderr);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
