import React, { useEffect, useRef, useState } from "react";
import type { Backend } from "./session";

export type BrowserMode = "managed" | "installed" | "none";
export type Config = { host: string | null; browser: BrowserMode };
type Check = { label: string; status: "ok" | "error" | "warning" | "info"; detail: string };
type DoctorReport = { checks: Check[]; canContinue: boolean; sshOk: boolean; raw: string; advice: string };

export function OnboardingModal({ backend, config, initialError, browserBusy, onOpenBrowser, onSaved, onClose }: {
  backend: Backend;
  config: Config;
  initialError: string;
  browserBusy: boolean;
  onOpenBrowser: (host: string) => Promise<void>;
  onSaved: (config: Config) => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [host, setHost] = useState(config.host ?? "");
  const [browser, setBrowser] = useState<BrowserMode>(config.browser);
  const [hosts, setHosts] = useState<string[]>([]);
  const [step, setStep] = useState(1);
  const [report, setReport] = useState<DoctorReport | null>(null);
  const [error, setError] = useState(initialError);
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    dialog.current?.showModal();
    let current = true;
    backend.call("list_ssh_hosts").then(value => {
      if (current) setHosts(value as string[]);
    }).catch(e => { if (current) setError(previous => [previous, String(e)].filter(Boolean).join("\n")); });
    return () => { current = false; mounted.current = false; };
  }, [backend]);

  async function run(action: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try { await action(); }
    catch (e) { setError(String(e)); }
    finally { lock.current = false; setBusy(false); }
  }

  async function save() {
    await run(async () => {
      const value = { host: host.trim(), browser };
      await backend.call("save_claudette_config", value);
      setHost(value.host);
      onSaved(value);
      setReport(null);
      setStep(2);
    });
  }

  async function diagnose() {
    await run(async () => {
      setReport(null);
      setReport(await backend.call("run_doctor", { host }) as DoctorReport);
    });
  }

  function close() {
    if (!lock.current) onClose();
  }

  return <dialog ref={dialog} className="onboarding" aria-labelledby="setup-title"
    onCancel={event => { event.preventDefault(); close(); }}>
    <div className="setup-header">
      <div><p className="label">第 {step} 步，共 3 步</p>
        <h2 id="setup-title">{step === 1 ? "配置远程主机" : step === 2 ? "检测连接与环境" : "远程浏览器"}</h2></div>
      <button type="button" onClick={close} disabled={busy} aria-label="关闭配置">关闭</button>
    </div>
    {step === 1 && <div className="setup-fields">
      <label htmlFor="setup-host">SSH 主机或别名</label>
      <input id="setup-host" className="host" list="setup-hosts" value={host} autoFocus
        onChange={event => setHost(event.target.value)} disabled={busy} />
      <datalist id="setup-hosts">{hosts.map(name => <option key={name} value={name} />)}</datalist>
      <label htmlFor="setup-browser">远程浏览器模式</label>
      <select id="setup-browser" className="host" value={browser} disabled={busy}
        onChange={event => setBrowser(event.target.value as BrowserMode)}>
        <option value="managed">managed</option>
        <option value="installed">installed</option>
        <option value="none">none</option>
      </select>
      <p className="muted">可选择 SSH 配置中的别名或手动输入。</p>
      <div className="setup-actions"><button className="send" type="button" disabled={busy || !host.trim()}
        onClick={() => void save()}>保存并继续</button></div>
    </div>}
    {step === 2 && <div className="setup-fields">
      <p>检查 {host} 的 SSH 连接和 Claudette 运行环境。</p>
      <div className="setup-actions">
        <button type="button" disabled={busy} onClick={() => setStep(1)}>返回</button>
        <button type="button" disabled={busy} onClick={() => void diagnose()}>{report ? "重新检测" : "运行检测"}</button>
      </div>
      {busy && <p role="status">正在处理…</p>}
      {report && <>
        <ul className="setup-checks">{report.checks.map((check, index) =>
          <li key={index} className={`check-${check.status}`}>
            <strong>{check.status === "ok" ? "通过" : check.status === "error" ? "失败" : check.status === "warning" ? "注意" : "信息"} · {check.label}</strong>
            {check.detail && <span> {check.detail}</span>}
          </li>)}</ul>
        {report.advice && <p>{report.advice}</p>}
        {report.raw && <details open><summary>诊断原始输出</summary><pre className="setup-output">{report.raw}</pre></details>}
        {!report.sshOk && <button type="button" disabled={busy}
          onClick={() => void run(async () => { await backend.call("open_ssh_terminal", { host }); })}>打开终端完成 SSH 首次确认</button>}
        {report.canContinue && <div className="setup-actions"><button className="send" type="button" disabled={busy}
          onClick={() => setStep(3)}>继续</button></div>}
      </>}
    </div>}
    {step === 3 && <div className="setup-fields">
      <p>{browser === "none" ? "当前浏览器模式为 none，可直接进入主界面。" : "可打开远程浏览器完成登录，或直接进入主界面。"}</p>
      <div className="setup-actions">
        <button type="button" disabled={busy} onClick={() => setStep(2)}>返回</button>
        {browser !== "none" && <button type="button" disabled={busy || browserBusy}
          onClick={() => { setError(""); void onOpenBrowser(host).catch(e => { if (mounted.current) setError(String(e)); }); }}>打开远程浏览器</button>}
        <button className="send" type="button" disabled={busy} onClick={close}>进入主界面</button>
      </div>
    </div>}
    {error && <p role="alert" className="error">{error}</p>}
  </dialog>;
}
