#[cfg(target_os = "macos")]
mod app {
    use claudee_desktop::{config, doctor, session, sidecar};
    use serde::Serialize;
    use serde_json::json;
    use std::{path::PathBuf, sync::Mutex};
    use tauri::{Emitter, Manager};

    type Active = Mutex<Option<(String, session::Session)>>;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SidecarStatus { executable: String }

    fn executable(_app: &tauri::AppHandle) -> Result<PathBuf, String> {
        #[cfg(debug_assertions)]
        if let Some(value) = std::env::var_os("CLAUDETTE_BIN") {
            let path = PathBuf::from(value);
            if !path.is_absolute() || !path.is_file() { return Err("CLAUDETTE_BIN 必须是有效的绝对路径。".into()); }
            return Ok(path);
        }
        #[cfg(all(dev, debug_assertions))]
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
        #[cfg(not(all(dev, debug_assertions)))]
        let path = _app.path().resource_dir().map_err(|err| err.to_string())?;
        sidecar::locate(&path, std::env::consts::ARCH)
    }

    #[tauri::command]
    fn list_ssh_hosts() -> Result<Vec<String>, String> {
        config::list_ssh_hosts()
    }

    #[tauri::command]
    fn get_claudette_config() -> Result<config::Config, String> {
        config::get_claudette_config()
    }

    #[tauri::command]
    fn save_claudette_config(host: String, browser: String) -> Result<(), String> {
        config::save_claudette_config(host, browser)
    }

    fn target(host: Option<String>) -> Result<(String, String), String> {
        let config = config::get_claudette_config()?;
        let host = host.or(config.host).ok_or("请先在配置中选择 SSH 主机。")?;
        Ok((host, config.browser))
    }

    #[tauri::command]
    async fn run_doctor(app: tauri::AppHandle, host: Option<String>) -> Result<doctor::DoctorReport, String> {
        tauri::async_runtime::spawn_blocking(move || {
            let (host, browser) = target(host)?;
            doctor::run_doctor(&executable(&app)?, &host, &browser)
        }).await.map_err(|e| e.to_string())?
    }

    #[tauri::command]
    async fn open_ssh_terminal(host: String) -> Result<(), String> {
        tauri::async_runtime::spawn_blocking(move || doctor::open_ssh_terminal(&host))
            .await.map_err(|e| e.to_string())?
    }

    #[tauri::command]
    async fn open_remote_browser(app: tauri::AppHandle, host: Option<String>, url: Option<String>) -> Result<(), String> {
        tauri::async_runtime::spawn_blocking(move || {
            let (host, mode) = target(host)?;
            app.state::<doctor::Browser>().open(&executable(&app)?, &host, &mode, url.as_deref())
        }).await.map_err(|e| e.to_string())?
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
            .manage(doctor::Browser::default())
            .plugin(tauri_plugin_dialog::init())
            .invoke_handler(tauri::generate_handler![list_ssh_hosts, get_claudette_config, save_claudette_config,
                run_doctor, open_ssh_terminal, open_remote_browser, sidecar_status, start_session, send_message, respond_permission, stop_session])
            .on_window_event(|window, event| {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    window.state::<doctor::Browser>().stop();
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
