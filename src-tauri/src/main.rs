#[cfg(target_os = "macos")]
mod app {
    use claudee_desktop::{session, sidecar};
    use serde::Serialize;
    use serde_json::json;
    use std::{path::PathBuf, sync::Mutex};
    use tauri::{Emitter, Manager};

    type Active = Mutex<Option<(String, session::Session)>>;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SidecarStatus { executable: String }

    fn executable(app: &tauri::AppHandle) -> Result<PathBuf, String> {
        #[cfg(debug_assertions)]
        if let Some(value) = std::env::var_os("CLAUDETTE_BIN") {
            let path = PathBuf::from(value);
            if !path.is_absolute() || !path.is_file() { return Err("CLAUDETTE_BIN 必须是有效的绝对路径。".into()); }
            return Ok(path);
        }
        let path = app.path().resource_dir().map_err(|err| err.to_string())?;
        sidecar::locate(&path, std::env::consts::ARCH)
    }

    #[tauri::command]
    fn sidecar_status(app: tauri::AppHandle) -> Result<SidecarStatus, String> {
        let file = executable(&app)?;
        Ok(SidecarStatus { executable: file.file_name().unwrap_or_default().to_string_lossy().into() })
    }

    #[tauri::command]
    fn start_session(app: tauri::AppHandle, active: tauri::State<'_, Active>,
        workspace_path: PathBuf, host: String, tab_id: String) -> Result<(), String> {
        let mut slot = active.lock().unwrap();
        if slot.as_ref().is_some_and(|(_, s)| s.active()) { return Err("已有会话。".into()); }
        if tab_id.is_empty() || tab_id.len() > 80 { return Err("无效会话编号。".into()); }
        let file = executable(&app)?;
        let command = session::command(&file, &workspace_path, &host)?;
        let id = tab_id.clone();
        let session = session::Session::start(command, move |event| {
            let _ = app.emit("session:event", json!({"tabId":id, "event":event}));
        })?;
        *slot = Some((tab_id, session));
        Ok(())
    }

    fn with_session(active: &Active, tab_id: &str, f: impl FnOnce(&session::Session) -> Result<(), String>) -> Result<(), String> {
        let slot = active.lock().unwrap();
        let (_, session) = slot.as_ref().filter(|(id, _)| id == tab_id).ok_or("会话已结束。")?;
        f(session)
    }

    #[tauri::command]
    fn send_message(active: tauri::State<'_, Active>, tab_id: String, content: String) -> Result<(), String> {
        with_session(&active, &tab_id, |session| session.prompt(&content))
    }

    #[tauri::command]
    fn respond_permission(active: tauri::State<'_, Active>, tab_id: String, request_id: String, allow: bool) -> Result<(), String> {
        with_session(&active, &tab_id, |session| session.decide(&request_id, allow))
    }

    #[tauri::command]
    fn stop_session(active: tauri::State<'_, Active>, tab_id: String) -> Result<(), String> {
        with_session(&active, &tab_id, |session| { session.stop(); Ok(()) })
    }

    pub fn run() {
        tauri::Builder::default()
            .manage(Active::default())
            .plugin(tauri_plugin_dialog::init())
            .invoke_handler(tauri::generate_handler![sidecar_status, start_session, send_message, respond_permission, stop_session])
            .on_window_event(|window, event| {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    let active = window.state::<Active>();
                    if let Some((_, session)) = active.lock().unwrap().take() { session.stop(); }
                }
            })
            .run(tauri::generate_context!())
            .expect("Claudee could not start");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    app::run();
    #[cfg(not(target_os = "macos"))]
    eprintln!("Claudee Desktop is a macOS application; use cargo test for portable checks.");
}
