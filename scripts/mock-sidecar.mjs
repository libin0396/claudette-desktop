#!/usr/bin/env node
import { createInterface } from "node:readline";
import { readFileSync, writeFileSync } from "node:fs";

if (process.env.CLAUDETTE_HOST !== "mock") process.exit(80);
const readme = readFileSync("README.md", "utf8");
if (!readme.startsWith("# Synthetic Claudee M1 fixture")) process.exit(81);
const output = x => process.stdout.write(JSON.stringify(x) + "\n");
const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
const frame = (type, fields = {}) => output({ type, ...fields });
let phase = "";
let turn = 0;

function approval(id, filename) {
  frame("control_request", { request_id: id, request: {
    subtype: "can_use_tool", tool_name: "Write", input: { file_path: filename, content: "fixture only" },
  } });
}

for await (const line of lines) {
  const f = JSON.parse(line);
  if (f.type === "control_request" && f.request?.subtype === "initialize") {
    frame("control_response", { response: { subtype: "success", request_id: f.request_id, response: { commands: [], models: [] } } });
  } else if (f.type === "user") {
    turn += 1;
    if (turn > 1) process.exit(83);
    frame("system", { subtype: "init", session_id: "mock-session", cwd: process.cwd(), model: "fixture", tools: ["Read", "Write"] });
    frame("future_fixture", { extra: { preserve: true } });
    const text = "这是 README 的摘要。";
    frame("stream_event", { session_id: "mock-session", event: { type: "message_start", message: { id: "msg-fixture", content: [] } } });
    frame("stream_event", { event: { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "这是 README" } } });
    process.stderr.write("claudette: the connection to mock was lost; the session waits while claudette reconnects\n");
    await pause(250);
    process.stderr.write("claudette: reconnected to mock after 1s\n");
    frame("stream_event", { event: { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: " 的摘要。" } } });
    frame("assistant", { message: { id: "msg-fixture", content: [
      { type: "text", text },
      { type: "tool_use", id: "read-1", name: "Read", input: { file_path: "README.md" } },
    ] } });
    frame("user", { message: { role: "user", content: [
      { type: "tool_result", tool_use_id: "read-1", content: readme.trim() },
    ] } });
    phase = "denial";
    approval("req-denied", "denied.txt");
  } else if (f.type === "control_response" && phase === "denial") {
    if (f.response?.request_id !== "req-denied" || f.response?.response?.behavior !== "deny") process.exit(84);
    phase = "allow";
    approval("req-approved", "approved.txt");
  } else if (f.type === "control_response" && phase === "allow") {
    const response = f.response?.response;
    if (f.response?.request_id !== "req-approved" || response?.behavior !== "allow" ||
        response?.updatedInput?.file_path !== "approved.txt" || response?.updatedPermissions) process.exit(85);
    writeFileSync("approved.txt", "fixture only", { flag: "wx" });
    frame("result", { subtype: "success", is_error: false, session_id: "mock-session", duration_ms: 500, usage: { input_tokens: 5, output_tokens: 8 } });
    phase = "done";
  }
}
