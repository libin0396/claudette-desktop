import React, { useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import highlight from "highlight.js/lib/common";
import { OnboardingModal } from "./OnboardingModal";
import type { Config } from "./OnboardingModal";


function Block({ language, source }: { language: string; source: string }) {
  const colors = language && highlight.getLanguage(language)
    ? highlight.highlight(source, { language, ignoreIllegals: true }).value : null;
  return <pre className="code">
    {colors === null ? <code>{source}</code> : <code dangerouslySetInnerHTML={{ __html: colors }} />}
  </pre>;
}

function Markdown({ value }: { value: string }) {
  return <div className="markdown">
    <ReactMarkdown
      skipHtml
      remarkPlugins={[remarkGfm]}
      components={{
        a: ({ children }) => <span className="underline">{children}</span>,
        img: ({ alt }) => <span>{alt || "图片（不自动加载）"}</span>,
        pre: ({ children }) => <>{children}</>,
        code: ({ className, children }) => {
          const lang = /^language-([a-z0-9_+-]+)$/i.exec(className ?? "")?.[1] ?? "";
          const source = String(children);
          return lang || source.endsWith("\n") ? <Block language={lang} source={source} /> : <code>{children}</code>;
        },
      }}
    >{value}</ReactMarkdown>
  </div>;
}


import { initial, receive } from "./session";
import type { Backend } from "./session";

export function App({ backend }: { backend?: Backend }) {
  const [project, setProject] = useState("");
  const [host, setHost] = useState("");
  const [draft, setDraft] = useState("");
  const [state, setState] = useState(initial);
  const [error, setError] = useState("");
  const [subscribed, setSubscribed] = useState(false);
  const [config, setConfig] = useState<Config>({ host: null, browser: "none" });
  const [showSetup, setShowSetup] = useState(false);
  const [configError, setConfigError] = useState("");
  const [browserBusy, setBrowserBusy] = useState(false);
  const browserLock = useRef(false);
  const hostEdited = useRef(false);
  useEffect(() => {
    if (!backend) return;
    let current = true;
    backend.call("get_claudette_config").then(value => {
      if (!current) return;
      const saved = value as Config;
      setConfig(saved);
      if (!hostEdited.current) setHost(saved.host ?? "");
      if (!saved.host) setShowSetup(true);
    }).catch(e => {
      if (current) { setConfigError(String(e)); setShowSetup(true); }
    });
    return () => { current = false; };
  }, [backend]);
  useEffect(() => {
    if (!backend) return;
    let unlisten: (() => void) | undefined;
    let current = true;
    backend.subscribe(event => { if (current) setState(s => receive(s, event)); }).then(cleanup => {
      if (current) { unlisten = cleanup; setSubscribed(true); } else cleanup();
    }).catch(e => { if (current) setError(String(e)); });
    return () => { current = false; unlisten?.(); };
  }, [backend]);

  async function choose() {
    try {
      const path = await backend?.chooseDirectory();
      if (path) setProject(path);
    } catch (e) { setError(String(e)); }
  }

  async function openBrowser(browserHost: string) {
    if (!backend || browserLock.current) return;
    browserLock.current = true;
    setBrowserBusy(true);
    setError("");
    try { await backend.call("open_remote_browser", { host: browserHost, url: null }); }
    catch (e) { setError(String(e)); throw e; }
    finally { browserLock.current = false; setBrowserBusy(false); }
  }

  async function connect() {
    if (!backend || !project || !host.trim() || state.tab) return;
    const id = crypto.randomUUID();
    setError("");
    setState({ ...initial, tab: id, status: "正在连接…" });
    try { await backend.call("start_session", { tabId: id, workspacePath: project, host: host.trim() }); }
    catch (e) { setError(String(e)); setState(initial); }
  }

  async function send() {
    const content = draft.trim();
    if (!backend || !state.ready || state.busy || !content) return;
    const messageId = crypto.randomUUID();
    setDraft("");
    setState(s => ({ ...s, busy: true, items: [...s.items, { id: messageId, kind: "user", text: content }] }));
    try { await backend.call("send_message", { tabId: state.tab, content }); }
    catch (e) { setError(String(e)); setDraft(content); setState(s => ({ ...s, busy: false, items: s.items.filter(i => i.id !== messageId) })); }
  }

  async function approve(requestId: string, allow: boolean) {
    const tab = state.tab;
    setState(s => ({ ...s, items: s.items.map(i => i.kind === "approval" && i.id === requestId ? { ...i, active: false } : i) }));
    try { await backend?.call("respond_permission", { tabId: tab, requestId, allow }); }
    catch (e) { setError(String(e)); }
  }

  async function stop() {
    try {
      await backend?.call("stop_session", { tabId: state.tab });
      setState(s => s.tab ? { ...s, ready: false, status: "正在断开…" } : s);
    } catch (e) { setError(String(e)); }
  }

  return <main className="app">
    <header className="header">
      <div className="flex items-center gap-3">
        <div className="brand" aria-hidden="true">C</div>
        <div><h1 className="font-semibold">Claudee</h1><p className="muted text-xs">Claudette 桌面客户端</p></div>
      </div>
      <div className="flex items-center gap-2 min-w-0">
        {project && <span className="project truncate" title={project}>{project}</span>}
        <button type="button" onClick={() => setShowSetup(true)} disabled={!backend}>配置 / 诊断</button>
        <button type="button" onClick={choose} disabled={!backend || !!state.tab}>选择本机项目</button>
      </div>
    </header>

    <section className="feed" aria-label="对话">
      <div className="mb-4 flex items-center gap-2">
        <input className="host" aria-label="SSH 主机" placeholder="SSH 主机或别名" value={host} disabled={!!state.tab}
          onChange={e => { hostEdited.current = true; setHost(e.target.value); }} />
        {state.tab
          ? <button type="button" onClick={stop}>断开</button>
          : <button type="button" onClick={connect} disabled={!subscribed || !project || !host.trim()}>连接</button>}
      </div>
      {!state.items.length && <div className="intro">
        <span className="label">本机工作区</span>
        <h2>一个项目，一次对话。</h2>
        <p>Claude Code 在远端运行，项目和工具在本机处理。请只连接你信任的主机。</p>
        {!backend && <p>网页版仅显示界面。对话需要 macOS 应用或测试桥接。</p>}
      </div>}
      {state.items.map(item => <article key={item.id} className="card mb-3">
        {item.kind === "tool" ? <details className="tool"><summary>{item.name}</summary><pre>{item.input}</pre>
          {item.output !== undefined && <pre className="mt-2">{item.output}</pre>}</details>
          : item.kind === "approval" ? <>
            <p className="label">本机审批 · {item.name}</p><pre className="tool whitespace-pre-wrap">{item.input}</pre>
            <div className="flex gap-2 mt-2">
              <button disabled={!item.active} onClick={() => approve(item.id, false)}>拒绝</button>
              <button disabled={!item.active} onClick={() => approve(item.id, true)}>仅允许这一次</button>
            </div>
          </> : <><p className="label">{item.kind === "assistant" ? "Claude" : item.kind === "user" ? "你" : "提示"}</p>
            {item.kind === "assistant" ? <Markdown value={item.text} /> : <p className="whitespace-pre-wrap">{item.text}</p>}
          </>}
      </article>)}
      {error && <p role="alert" className="error">{error}</p>}
    </section>

    <footer className="footer">
      <label className="sr-only" htmlFor="prompt">消息</label>
      <div className="composer">
        <textarea id="prompt" placeholder={state.ready ? "给 Claude 发消息" : "请先连接远端"} value={draft}
          disabled={!state.ready} onChange={e => setDraft(e.target.value)}
          onKeyDown={e => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void send(); } }} />
        <button className="send" disabled={!state.ready || state.busy || !draft.trim()} type="button" onClick={send}>发送</button>
      </div>
      <p role="status" className="muted mt-3 text-xs"><span className="dot" />{state.status}</p>
    </footer>
    {showSetup && backend && <OnboardingModal backend={backend} config={config} initialError={configError}
      browserBusy={browserBusy} onOpenBrowser={openBrowser}
      onClose={() => setShowSetup(false)} onSaved={value => {
        setConfig(value); setConfigError(""); setHost(value.host ?? ""); hostEdited.current = false;
      }} />}
  </main>;
}
