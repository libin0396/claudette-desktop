// Capture field shapes only from an actual Claudette process in a controlled workspace.
import { spawn } from "node:child_process";
import { isAbsolute, resolve } from "node:path";
import { createInterface } from "node:readline";
import { statSync } from "node:fs";

const [executable, project] = process.argv.slice(2);
if (!executable || !isAbsolute(executable) || !project || !statSync(project, { throwIfNoEntry: false })?.isDirectory()
    || !process.env.CLAUDETTE_HOST || process.env.CLAUDEE_PROBE_ISOLATED !== "1") {
  console.error("Use a controlled synthetic workspace and mocked remote, and set CLAUDEE_PROBE_ISOLATED=1.");
  process.exit(2);
}
const child = spawn(executable, [
  "-p", "--input-format", "stream-json", "--output-format", "stream-json",
  "--verbose", "--include-partial-messages", "--permission-prompt-tool", "stdio",
  "--permission-mode", "default", "--setting-sources=", "--strict-mcp-config",
  "--tools=Read,Glob,Grep,ToolSearch",
], { cwd: resolve(project), stdio: ["pipe", "pipe", "pipe"] });
const types = new Set();
const shapeKeys = value => value && typeof value === "object" ? Object.keys(value).sort() : [];
const init = "claudee-probe-init";
let prompted = false;
let timedOut = false;
let result = false;
let gotDelta = false;
let gotTool = false;
let stderrBytes = 0;
const send = frame => child.stdin.write(JSON.stringify(frame) + "\n");
const timer = setTimeout(() => { timedOut = true; child.kill("SIGTERM"); }, 60_000);
const killTimer = setTimeout(() => child.kill("SIGKILL"), 67_000);
child.stdin.on("error", () => {});
child.stderr.on("data", data => { stderrBytes += data.length; });
child.on("error", error => console.error("Spawn:", error.code || "failed"));
const reader = createInterface({ input: child.stdout, crlfDelay: Infinity });
reader.on("line", line => {
  let value;
  try { value = JSON.parse(line); } catch { return; }
  if (!value || typeof value !== "object" || Array.isArray(value)) return;
  const { type, message, event, request, response } = value;
  const key = [type, value.subtype, event?.type, request?.subtype].filter(x => typeof x === "string").join(":");
  if (!types.has(key) && types.size < 50) {
    types.add(key);
    console.log(JSON.stringify({
      type, subtype: value.subtype, eventType: event?.type, requestSubtype: request?.subtype,
      keys: shapeKeys(value), messageKeys: shapeKeys(message), eventKeys: shapeKeys(event),
      deltaKeys: shapeKeys(event?.delta), requestKeys: shapeKeys(request), responseKeys: shapeKeys(response),
      content: Array.isArray(message?.content) ? message.content.map(b => ({ type: b?.type, keys: shapeKeys(b) })) : undefined,
    }));
  }
  if (type === "control_response" && response?.request_id === init && response?.subtype === "success" && !prompted) {
    prompted = true;
    send({ type: "user", session_id: "", parent_tool_use_id: null,
           message: { role: "user", content: [{ type: "text", text: "列出当前目录文件并总结 README。只读，不运行命令、不写入文件。" }] } });
  }
  if (type === "control_request" && typeof value.request_id === "string") {
    send({ type: "control_response", response: { subtype: "success", request_id: value.request_id,
      response: { behavior: "deny", message: "The protocol probe does not approve actions." } } });
  }
  if (type === "stream_event" && event?.delta?.type === "text_delta") gotDelta = true;
  if (event?.content_block?.type === "tool_use" || message?.content?.some?.(b => b?.type === "tool_use")) gotTool = true;
  if (type === "result") {
    result = !value.is_error && value.subtype === "success";
    child.stdin.end();
  }
});
child.once("spawn", () => send({ type: "control_request", request_id: init, request: { subtype: "initialize", sdkMcpServers: [] } }));
child.once("close", (code, signal) => {
  clearTimeout(timer); clearTimeout(killTimer);
  console.error(JSON.stringify({ code, signal, timedOut, stderrBytes, actualFrameKinds: types.size, result, gotDelta, gotTool }));
  process.exitCode = code === 0 && !timedOut && result && gotDelta && gotTool ? 0 : 1;
});
