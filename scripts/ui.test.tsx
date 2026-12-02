import assert from "node:assert/strict";
import { test } from "node:test";
import { spawn } from "node:child_process";
import { readFile, mkdtemp, rm, writeFile, access } from "node:fs/promises";
import { tmpdir } from "node:os";
import { resolve, join } from "node:path";
import { createInterface } from "node:readline";
import { JSDOM } from "jsdom";
import React, { act } from "react";
import type { Backend, BridgeEvent } from "../src/session";

test("React view and Rust bridge complete a mock chat and both permission decisions", { timeout: 15_000 }, async () => {
  const p = await mkdtemp(join(tmpdir(), "claudee-dom-"));
  await writeFile(join(p, "README.md"), "# Synthetic Claudee M1 fixture\nA small README.\n");
  const dom = new JSDOM("<!doctype html><div id='root'></div>", { url: "http://localhost/" });
  Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
  const { createRoot } = await import("react-dom/client");
  const { App } = await import("../src/App");
  const root = createRoot(document.getElementById("root")!);
  const bridge = spawn(process.env.CLAUDEE_TEST_BRIDGE || resolve("src-tauri/target/debug/claudee-mock-bridge"),
    [resolve("scripts/mock-sidecar.mjs")], { stdio: ["pipe", "pipe", "pipe"] });
  const lines = createInterface({ input: bridge.stdout, crlfDelay: Infinity });
  const pending = new Map<number, (e: unknown) => void>();
  let id = 0;
  let handler: ((event: BridgeEvent) => void) | undefined;
  let bridgeError = "";
  bridge.stderr.on("data", chunk => { bridgeError += String(chunk); });
  bridge.on("error", error => { bridgeError += String(error); });
  const incoming: BridgeEvent[] = [];
  const responses: { replyTo: number; error: unknown }[] = [];
  lines.on("line", line => {
    const msg = JSON.parse(line);
    if (typeof msg.replyTo === "number") {
      responses.push(msg);
    } else incoming.push(msg);
  });
  const backend: Backend = {
    subscribe: async fn => { handler = fn; return () => { handler = undefined; }; },
    chooseDirectory: async () => p,
    call: (command, args) => command === "get_claudette_config"
      ? Promise.resolve({ host: "mock", browser: "none" })
      : new Promise((resolve, reject) => {
      const n = ++id;
      pending.set(n, error => error ? reject(error) : resolve(undefined));
      bridge.stdin.write(JSON.stringify({ id: n, command, ...args }) + "\n");
    }),
  };
  const button = (name: string) => [...document.querySelectorAll("button")]
    .find(el => el.textContent === name && !el.disabled);
  const status = () => document.querySelector('[role="status"]')?.textContent;
  const until = async (condition: () => boolean) => {
    for (let i = 0; i < 200; ++i) {
      await act(async () => {
        for (const msg of incoming.splice(0)) handler?.(msg);
        for (const msg of responses.splice(0)) {
          pending.get(msg.replyTo)?.(msg.error);
          pending.delete(msg.replyTo);
        }
      });
      if (condition()) return;
      await new Promise(resolve => setTimeout(resolve, 15));
    }
    assert.fail(bridgeError || document.body.textContent || "DOM state did not arrive");
  };
  const click = async (name: string) => {
    const b = button(name);
    assert.ok(b, name);
    await act(async () => { b.click(); });
  };
  const input = async (selector: string, value: string) => {
    const el = document.querySelector(selector) as HTMLInputElement | HTMLTextAreaElement;
    assert.ok(el, selector);
    const proto = el.tagName === "TEXTAREA" ? dom.window.HTMLTextAreaElement.prototype : dom.window.HTMLInputElement.prototype;
    await act(async () => {
      Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(el, value);
      el.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
  };
  try {
    await act(async () => root.render(<App backend={backend} />));
    await click("选择本机项目");
    await input('input[aria-label="SSH 主机"]', "mock");
    await click("连接");
    await until(() => status() === "已连接");
    await input("#prompt", "列出当前目录文件并总结 README");
    await click("发送");
    await until(() => status() === "SSH 重连中");
    assert.match(document.body.textContent!, /这是 README/);
    await until(() => !!button("拒绝"));
    assert.match(document.body.textContent!, /这是 README 的摘要。/);
    const tool = document.querySelector("details")!;
    assert.equal(tool.querySelector("summary")?.textContent, "Read");
    await act(async () => tool.querySelector("summary")?.click());
    assert.match(tool.textContent!, /A small README/);
    await click("拒绝");
    await until(() => !!button("仅允许这一次"));
    await click("仅允许这一次");
    await until(() => status() === "已连接");
    assert.equal(await readFile(join(p, "approved.txt"), "utf8"), "fixture only");
    await assert.rejects(access(join(p, "denied.txt")));
    await click("断开");
    await until(() => status() === "已断开");
  } finally {
    if (bridge.exitCode === null) bridge.stdin.end();
    await act(async () => root.unmount());
    lines.close();
    dom.window.close();
    await rm(p, { recursive: true, force: true });
  }
});
