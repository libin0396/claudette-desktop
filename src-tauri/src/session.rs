use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{SyncSender, sync_channel}},
    thread,
    time::Duration,
};

const INIT: &str = "claudee-init";
const MAX_LINE: u64 = 2 * 1024 * 1024;
const MUTATIONS: [&str; 4] = ["Bash", "Write", "Edit", "NotebookEdit"];

pub fn parse(line: &[u8]) -> Result<Value, String> {
    let value: Value = serde_json::from_slice(line).map_err(|error| error.to_string())?;
    if !value.is_object() || value["type"].as_str().is_none() {
        return Err("NDJSON line is not an event object".to_owned());
    }
    Ok(value)
}

pub fn host_valid(host: &str) -> bool {
    !host.is_empty() && host.len() <= 253 && !host.starts_with('-') &&
        host.split('@').count() <= 2 && host.split('@').all(|part|
            part.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric) &&
            part.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)))
}

pub(crate) fn sidecar_command(executable: &Path, host: &str) -> Result<Command, String> {
    if !host_valid(host) { return Err("请输入 SSH 主机名、IPv4 或 SSH 别名；端口请写在 SSH 配置中。".into()); }
    let mut child = Command::new(executable);
    child.env_clear();
    for key in ["HOME", "USER", "LOGNAME", "SHELL", "SSH_AUTH_SOCK", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) { child.env(key, value); }
    }
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let home_local = std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/bin"));
    let mut paths = Vec::new();
    if let Some(p) = home_local { paths.push(p); }
    paths.extend(std::env::split_paths(&inherited).filter(|p| p.is_absolute()));
    paths.extend(["/opt/homebrew/bin","/usr/local/bin","/usr/bin","/bin","/usr/sbin","/sbin"].map(std::path::PathBuf::from));
    let path = std::env::join_paths(paths).map_err(|error| error.to_string())?;
    child.env("PATH", path)
        .env("LANG","en_US.UTF-8")
        .env("CLAUDETTE_HOST",host)
        .env("CLAUDETTE_PREFIX","+")
        .env("CLAUDETTE_FORWARD_CLAUDE_ENV","false")
        .env("CLAUDETTE_FORWARD_ENV",",")
        .env("CLAUDETTE_LOG","/dev/null")
        .env("CLAUDETTE_SSH","/usr/bin/ssh -oBatchMode=yes -oStrictHostKeyChecking=yes -oForwardAgent=no -oConnectTimeout=8");
    Ok(child)
}

pub fn command(executable: &Path, project: &Path, host: &str) -> Result<Command, String> {
    let mut child = sidecar_command(executable, host)?;
    let cwd = project.canonicalize().map_err(|e| e.to_string())?;
    if !cwd.is_dir() || cwd.parent().is_none() || std::env::var_os("HOME").is_some_and(|h|
        Path::new(&h).canonicalize().is_ok_and(|p| p == cwd)) {
        return Err("请选择具体项目，不要选择整个磁盘或主目录。".into());
    }
    child.current_dir(cwd).env("CLAUDETTE_BROWSER", "none");
    child.args(["-p","--input-format","stream-json","--output-format","stream-json","--verbose",
        "--include-partial-messages","--permission-prompt-tool","stdio","--permission-mode","default",
        "--setting-sources=","--strict-mcp-config","--tools=Read,Glob,Grep,Bash,Write,Edit,NotebookEdit,ToolSearch"]);
    child.arg(format!("--settings={}", json!({"permissions":{"ask": MUTATIONS.map(|tool|format!("mcp__cc__{tool}"))}})));
    Ok(child)
}

fn permission(id: &str, answer: Option<Value>) -> Value {
    let response = match answer {
        Some(answer) => json!({"subtype":"success","request_id":id,"response":answer}),
        None => json!({"subtype":"error","request_id":id,"error":"Unsupported host request"}),
    };
    json!({"type":"control_response","response":response})
}

#[derive(Default)]
struct State {
    ready: bool,
    busy: bool,
    pending: HashMap<String, Value>,
    seen: HashSet<String>,
}

type Emitter = dyn Fn(Value) + Send + Sync + 'static;

pub struct Session {
    shared: Arc<Inner>,
}

struct Inner {
    child: Mutex<Child>,
    state: Mutex<State>,
    stopped: AtomicBool,
    writer: SyncSender<Value>,
    emit: Box<Emitter>,
}

impl Inner {
    fn send(&self, frame: Value) -> Result<(), String> {
        if self.stopped.load(Ordering::Acquire) { return Err("会话已停止。".into()); }
        self.writer.try_send(frame).map_err(|_| "会话输入不可用。".into())
    }

    fn stop(self: &Arc<Self>) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            self.state.lock().unwrap().pending.clear();
            let mut child = self.child.lock().unwrap();
            if matches!(child.try_wait(), Ok(None)) {
                unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM); }
            }
            drop(child);
            let shared = self.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(4));
                let mut child = shared.child.lock().unwrap();
                if matches!(child.try_wait(), Ok(None)) { let _ = child.kill(); }
            });
        }
    }

    fn event(self: &Arc<Self>, frame: Value) {
        let mut response = None;
        {
            let mut state = self.state.lock().unwrap();
            if self.stopped.load(Ordering::Acquire) { return; }
            match frame["type"].as_str() {
                Some("control_response") if frame["response"]["request_id"] == INIT => {
                    state.ready = frame["response"]["subtype"] == "success";
                }
                Some("control_cancel_request") => {
                    if let Some(id) = frame["request_id"].as_str() { state.pending.remove(id); }
                }
                Some("control_request") => {
                    let Some(id) = frame["request_id"].as_str().filter(|id| !id.is_empty() && id.len() <= 128) else { return };
                    if !state.seen.insert(id.to_owned()) { return; }
                    if state.seen.len() > 4096 {
                        drop(state);
                        (self.emit)(json!({"kind":"error","text":"控制请求过多，会话已停止。"}));
                        self.stop();
                        return;
                    }
                    let r = &frame["request"];
                    let tool = r["tool_name"].as_str().unwrap_or_default();
                    if r["subtype"] != "can_use_tool" {
                        response = Some(permission(id, None));
                    } else if state.ready && state.busy && state.pending.len() < 8 &&
                        MUTATIONS.contains(&tool) && r["input"].is_object() &&
                        r["input"].to_string().len() <= 20_000 {
                        state.pending.insert(id.to_owned(),r["input"].clone());
                    } else {
                        response = Some(permission(id, Some(json!({"behavior":"deny","message":"Request not eligible for approval."}))));
                    }
                }
                Some("result") => { state.busy = false; state.pending.clear(); }
                _ => {}
            }
        }
        if let Some(answer) = response {
            if let Err(text) = self.send(answer) { (self.emit)(json!({"kind":"error","text":text})); self.stop(); }
            return;
        }
        (self.emit)(json!({"kind":"frame","frame":frame}));
    }
}

impl Session {
    pub fn start(mut command: Command, emit: impl Fn(Value) + Send + Sync + 'static) -> Result<Self, String> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, rx) = sync_channel::<Value>(32);
        let inner = Arc::new(Inner {
            child: Mutex::new(child), state: Mutex::new(State::default()),
            stopped: AtomicBool::new(false), writer: tx, emit: Box::new(emit),
        });
        let writer_state = Arc::downgrade(&inner);
        thread::spawn(move || {
            let mut out = stdin;
            for frame in rx {
                let Some(this) = writer_state.upgrade() else { break };
                if this.stopped.load(Ordering::Acquire) { break; }
                if serde_json::to_writer(&mut out, &frame).is_err() || out.write_all(b"\n").is_err() || out.flush().is_err() {
                    (this.emit)(json!({"kind":"error","text":"会话输入中断。"}));
                    this.stop();
                    break;
                }
            }
        });
        let diagnostics = inner.clone();
        thread::spawn(move || read_lines(stderr, |line| {
            let text = String::from_utf8_lossy(line).trim().to_owned();
            if !text.is_empty() { (diagnostics.emit)(json!({"kind":"diagnostic","text":text})); }
        }));
        let reader = inner.clone();
        thread::spawn(move || {
            read_lines(stdout, |line| match parse(line) {
                Ok(value) => reader.event(value),
                Err(_) => (reader.emit)(json!({"kind":"diagnostic","text":"忽略无效 NDJSON 行。"})),
            });
            let status = loop {
                let status = reader.child.lock().unwrap().try_wait();
                match status {
                    Ok(Some(code)) => break code.code(),
                    Err(_) => break None,
                    _ => thread::sleep(Duration::from_millis(25)),
                }
            };
            reader.stopped.store(true, Ordering::Release);
            (reader.emit)(json!({"kind":"exit","code":status}));
            // Wake the writer so its stdin handle closes even if the host keeps the session handle.
            let _ = reader.writer.try_send(Value::Null);
        });
        let session = Self { shared: inner };
        session.shared.send(json!({"type":"control_request","request_id":INIT,
             "request":{"subtype":"initialize","sdkMcpServers":[]}}))?;
        Ok(session)
    }

    pub fn prompt(&self, input: &str) -> Result<(), String> {
        let input = input.trim();
        if input.is_empty() || input.len() > 48_000 { return Err("消息为空或太长。".into()); }
        let mut state = self.shared.state.lock().unwrap();
        if !state.ready || state.busy { return Err("会话尚未就绪或当前轮还未结束。".into()); }
        self.shared.send(json!({"type":"user","session_id":"","parent_tool_use_id":null,
            "message":{"role":"user","content":[{"type":"text","text":input}]}}))?;
        state.busy = true;
        Ok(())
    }

    pub fn decide(&self, id: &str, allow: bool) -> Result<(), String> {
        let mut state = self.shared.state.lock().unwrap();
        let input = state.pending.remove(id).ok_or("该请求已失效。")?;
        let answer = if allow { json!({"behavior":"allow","updatedInput":input}) }
            else { json!({"behavior":"deny","message":"User declined this operation."}) };
        self.shared.send(permission(id, Some(answer)))
    }

    pub fn stop(&self) { self.shared.stop(); }
    pub fn active(&self) -> bool { !self.shared.stopped.load(Ordering::Acquire) }
}

impl Drop for Session { fn drop(&mut self) { self.stop(); } }

fn read_lines(input: impl Read, mut handle: impl FnMut(&[u8])) {
    let mut reader = BufReader::new(input);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) if n as u64 > MAX_LINE => {
                if buffer.last() == Some(&b'\n') { continue; }
                loop {
                    match reader.fill_buf() {
                        Ok([]) | Err(_) => return,
                        Ok(current) => {
                            let found = current.iter().position(|&b| b == b'\n');
                            let consume = found.map_or(current.len(), |i| i + 1);
                            reader.consume(consume);
                            if found.is_some() { break; }
                        }
                    }
                }
            }
            Ok(_) => handle(&buffer),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unknown_event_and_additional_fields() {
        let raw = br#"{"type":"future_event","nested":{"feature":[1,2]},"extra":true}"#;
        assert_eq!(parse(raw).unwrap(), serde_json::from_slice::<Value>(raw).unwrap());
        assert!(parse(b"not NDJSON").is_err());
        assert!(parse(b"[]").is_err());
        assert!(parse(b"{}").is_err());
    }

    #[test]
    fn rejects_ssh_option_like_hosts() {
        for host in ["-oProxyCommand","a@-b","a;b","a b","a@b@c",""] { assert!(!host_valid(host)); }
        for host in ["demo","alice@home.local","127.0.0.1"] { assert!(host_valid(host)); }
    }
}
