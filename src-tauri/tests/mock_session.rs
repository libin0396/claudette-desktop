use claudee_desktop::session::{Session, command};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}, sync::mpsc::channel, time::{Duration, SystemTime, UNIX_EPOCH}};

struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

#[test]
fn real_subprocess_completes_stream_and_one_time_permissions() {
    let path = std::env::temp_dir().join(format!("claudee-test-{}-{}", std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&path).unwrap();
    let _temp = Temp(path.clone());
    fs::write(path.join("README.md"), "# Synthetic Claudee M1 fixture\n").unwrap();
    let binary = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/mock-sidecar.mjs").canonicalize().unwrap();
    let cmd = command(&binary, &path, "mock").unwrap();
    let (tx, rx) = channel();
    let session = Session::start(cmd, move |event| { let _ = tx.send(event); }).unwrap();
    let mut found = [false; 6];
    loop {
        let event: Value = rx.recv_timeout(Duration::from_secs(8)).expect("child did not respond");
        if event["kind"] == "diagnostic" && event["text"].as_str().unwrap_or_default().contains("reconnects") { found[0] = true; }
        if event["kind"] == "exit" { panic!("mock exited before result: {event}"); }
        let frame = &event["frame"];
        match frame["type"].as_str() {
            Some("control_response") => session.prompt("列出当前目录并总结 README").unwrap(),
            Some("future_fixture") => found[1] = frame["extra"]["preserve"] == true,
            Some("stream_event") if frame["event"]["delta"]["type"] == "text_delta" => found[2] = true,
            Some("assistant") => found[3] = frame["message"]["content"][1]["type"] == "tool_use",
            Some("user") => found[4] = frame["message"]["content"][0]["type"] == "tool_result",
            Some("control_request") => {
                let id = frame["request_id"].as_str().unwrap();
                session.decide(id, id == "req-approved").unwrap();
                assert!(session.decide(id, true).is_err());
            }
            Some("result") => { found[5] = frame["subtype"] == "success"; break; }
            _ => {}
        }
    }
    assert!(found.into_iter().all(|value| value), "{found:?}");
    assert_eq!(fs::read_to_string(path.join("approved.txt")).unwrap(), "fixture only");
    assert!(!path.join("denied.txt").exists());
    session.stop();
}
