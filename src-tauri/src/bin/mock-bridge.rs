// Test host; excluded from default desktop builds.
use claudee_desktop::session::{Session, command};
use serde_json::{Value, json};
use std::{io::{self, BufRead, Write}, path::Path};

fn output(value: Value) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{value}");
}

fn main() -> Result<(), String> {
    let bin = std::env::args().nth(1).ok_or("Mock Sidecar path required")?;
    let mut active = None;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e|e.to_string())?;
        let frame: Value = serde_json::from_str(&line).map_err(|e|e.to_string())?;
        let request = frame["id"].clone();
        let result = match frame["command"].as_str().unwrap_or_default() {
            "start_session" => {
                let project = frame["workspacePath"].as_str().ok_or("No project")?;
                let host = frame["host"].as_str().ok_or("No host")?;
                let tab = frame["tabId"].clone();
                let cmd = command(Path::new(&bin), Path::new(project), host)?;
                match Session::start(cmd, move |event| output(json!({"tabId":tab,"event":event}))) {
                    Ok(session) => { active = Some(session); Ok(()) }
                    Err(error) => Err(error),
                }
            }
            "send_message" => active.as_ref().ok_or("No active session")?.prompt(frame["content"].as_str().unwrap_or_default()),
            "respond_permission" => active.as_ref().ok_or("No active session")?.decide(
                frame["requestId"].as_str().unwrap_or_default(), frame["allow"].as_bool().unwrap_or(false)),
            "stop_session" => { if let Some(s) = active.take() { s.stop(); } Ok(()) }
            _ => Err("Unknown test command".into()),
        };
        output(json!({"replyTo":request,"error":result.err()}));
    }
    Ok(())
}
