import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import React, { act } from "react";
import type { Backend } from "../src/session";

test("onboarding saves a host, retries diagnostics and opens the configured browser", async () => {
  const dom = new JSDOM("<!doctype html><div id='root'></div>", { url: "http://localhost/" });
  Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
  dom.window.HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  dom.window.HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
  const { createRoot } = await import("react-dom/client");
  const { App } = await import("../src/App");
  const root = createRoot(document.getElementById("root")!);
  const calls: { name: string; args?: Record<string, unknown> }[] = [];
  let attempt = 0;
  let finishBrowser: (() => void) | undefined;
  const backend: Backend = {
    subscribe: async () => () => {},
    chooseDirectory: async () => null,
    call: async (name, args) => {
      calls.push({ name, args });
      if (name === "get_claudette_config") return { host: null, browser: "none" };
      if (name === "list_ssh_hosts") return ["demo-vps", "test"];
      if (name === "run_doctor") {
        attempt++;
        return attempt === 1
          ? { checks: [{ label: "SSH", status: "error", detail: "连接失败" }], canContinue: false, sshOk: false, raw: "ssh failure", advice: "确认指纹" }
          : { checks: [{ label: "SSH", status: "ok", detail: "连接成功" }], canContinue: true, sshOk: true, raw: "doctor output", advice: "" };
      }
      if (name === "open_remote_browser") return new Promise<void>(resolve => { finishBrowser = resolve; });
      return undefined;
    },
  };
  const button = (name: string) => [...document.querySelectorAll("button")].find(el => el.textContent === name && !el.disabled);
  const click = async (name: string) => {
    const element = button(name);
    assert.ok(element, name);
    await act(async () => element.click());
  };
  try {
    await act(async () => root.render(<App backend={backend} />));
    assert.ok(document.querySelector("dialog[open]"));
    assert.match(document.body.textContent!, /配置远程主机/);
    assert.ok(document.querySelector('option[value="demo-vps"]'));
    const host = document.querySelector("#setup-host") as HTMLInputElement;
    await act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!.call(host, "demo-vps");
      host.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
    const browser = document.querySelector("#setup-browser") as HTMLSelectElement;
    await act(async () => {
      browser.value = "installed";
      browser.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
    });
    await click("保存并继续");
    assert.deepEqual(calls.find(c => c.name === "save_claudette_config")?.args, { host: "demo-vps", browser: "installed" });
    assert.equal((document.querySelector('input[aria-label="SSH 主机"]') as HTMLInputElement).value, "demo-vps");
    await click("运行检测");
    assert.match(document.body.textContent!, /ssh failure/);
    assert.match(document.body.textContent!, /确认指纹/);
    assert.ok(button("打开终端完成 SSH 首次确认"));
    await click("打开终端完成 SSH 首次确认");
    assert.deepEqual(calls.find(c => c.name === "open_ssh_terminal")?.args, { host: "demo-vps" });
    await click("重新检测");
    assert.match(document.body.textContent!, /doctor output/);
    assert.equal(button("打开终端完成 SSH 首次确认"), undefined);
    await click("继续");
    await click("打开远程浏览器");
    assert.deepEqual(calls.find(c => c.name === "open_remote_browser")?.args, { host: "demo-vps", url: null });
    assert.equal(button("打开远程浏览器"), undefined);
    await click("进入主界面");
    assert.equal(document.querySelector("dialog[open]"), null);
    await act(async () => finishBrowser?.());
    await click("配置 / 诊断");
    assert.ok(document.querySelector("dialog[open]"));
  } finally {
    await act(async () => root.unmount());
    dom.window.close();
  }
});

test("existing configuration prefills the host and read failures remain visible", async () => {
  const dom = new JSDOM("<!doctype html><div id='root'></div>", { url: "http://localhost/" });
  Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
  dom.window.HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  dom.window.HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
  const { createRoot } = await import("react-dom/client");
  const { App } = await import("../src/App");
  const root = createRoot(document.getElementById("root")!);
  let fail = false;
  const backend: Backend = {
    subscribe: async () => () => {},
    chooseDirectory: async () => null,
    call: async name => {
      if (name === "get_claudette_config") {
        if (fail) throw new Error("配置无法读取");
        return { host: "saved", browser: "none" };
      }
      if (name === "list_ssh_hosts") return [];
      return undefined;
    },
  };
  try {
    await act(async () => root.render(<App backend={backend} />));
    assert.equal((document.querySelector('input[aria-label="SSH 主机"]') as HTMLInputElement).value, "saved");
    assert.equal(document.querySelector("dialog[open]"), null);
    await act(async () => root.unmount());
    document.body.innerHTML = "<div id='root'></div>";
    const nextRoot = createRoot(document.getElementById("root")!);
    fail = true;
    await act(async () => nextRoot.render(<App backend={backend} />));
    assert.match(document.body.textContent!, /配置无法读取/);
    assert.ok(document.querySelector("dialog[open]"));
    await act(async () => nextRoot.unmount());
  } finally {
    dom.window.close();
  }
});
