use crate::session::{host_valid, sidecar_command};
use serde::Serialize;
use std::{
    io::Read,
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::Mutex,
};
use url::Url;

#[derive(Debug, Serialize)]
pub struct Check {
    pub label: String,
    pub status: &'static str,
    pub detail: String,
}

impl Check {
    fn new(label: &str, status: &'static str, detail: &str) -> Self {
        Self {
            label: label.into(),
            status,
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<Check>,
    pub ssh_ok: bool,
    pub can_continue: bool,
    pub raw: String,
    pub advice: String,
}

fn output_text(output: &Output) -> String {
    [output.stdout.as_slice(), output.stderr.as_slice()]
        .into_iter()
        .map(String::from_utf8_lossy)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn run_doctor(binary: &Path, host: &str, browser: &str) -> Result<DoctorReport, String> {
    let mut doctor = sidecar_command(binary, host)?;
    doctor.env("CLAUDETTE_BROWSER", browser).arg("+doctor");
    let mut ssh = sidecar_command(Path::new("/usr/bin/ssh"), host)?;
    ssh.args([
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=5",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ForwardAgent=no",
        "--",
        host,
        "true",
    ]);
    diagnose(ssh, doctor)
}

fn diagnose(mut ssh: Command, mut doctor: Command) -> Result<DoctorReport, String> {
    let batch = ssh.output().map_err(|e| format!("无法启动 SSH：{e}"))?;
    let ssh_ok = batch.status.success();
    let batch_text = output_text(&batch);
    let mut report = DoctorReport {
        checks: vec![Check::new(
            "SSH BatchMode",
            if ssh_ok { "ok" } else { "error" },
            &batch_text,
        )],
        ssh_ok,
        can_continue: false,
        raw: batch_text,
        advice: String::new(),
    };
    if !ssh_ok {
        report.advice =
            "在终端核对主机指纹、用户名和 SSH 密钥。确认免密登录成功后重新检测。".into();
        return Ok(report);
    }
    let output = doctor
        .output()
        .map_err(|e| format!("无法启动 Claudette 诊断：{e}"))?;
    if !report.raw.is_empty() {
        report.raw.push('\n');
    }
    report.raw.push_str(&output_text(&output));
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((mark, row)) = line.split_once(' ') else {
            continue;
        };
        let status = match mark {
            "✓" => "ok",
            "✗" => "error",
            "!" => "warning",
            _ => continue,
        };
        let (label, detail) = row
            .trim()
            .split_once(char::is_whitespace)
            .unwrap_or((row.trim(), ""));
        report.checks.push(Check::new(label, status, detail.trim()));
    }
    report.can_continue =
        output.status.success() && !report.checks.iter().any(|c| c.status == "error");
    if !report.can_continue {
        if !report.checks.iter().any(|c| c.status == "error") {
            report.checks.push(Check::new(
                "Claudette +doctor",
                "error",
                &output.status.to_string(),
            ));
        }
        report.advice = "按失败项及原始输出修复后重新检测。远端需要可执行的 Claude Code、sshfs、nc 和系统沙箱；浏览器设置可返回上一步修改。".into();
    }
    Ok(report)
}

fn terminal_command(host: &str) -> Result<Command, String> {
    if !host_valid(host) {
        return Err("无效的 SSH 主机。".into());
    }
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-e", r#"on run argv
set targetHost to item 1 of argv
tell application "Terminal"
    activate
    do script ("/usr/bin/ssh -o StrictHostKeyChecking=ask -o ForwardAgent=no -- " & quoted form of targetHost)
end tell
end run"#, host]);
    Ok(cmd)
}

pub fn open_ssh_terminal(host: &str) -> Result<(), String> {
    let output = terminal_command(host)?
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(output_text(&output))
    }
}

fn browser_command(
    binary: &Path,
    host: &str,
    browser: &str,
    url: Option<&str>,
) -> Result<Command, String> {
    let mut cmd = sidecar_command(binary, host)?;
    if !matches!(browser, "managed" | "installed") {
        return Err("请先在配置中选择 managed 或 installed 浏览器。".into());
    }
    cmd.env("CLAUDETTE_BROWSER", browser).arg("+browser");
    if let Some(raw) = url {
        let invalid = "地址必须是 HTTPS 或远端 http://localhost。";
        let parsed = Url::parse(raw).map_err(|_| invalid)?;
        if !(raw.starts_with("https://")
            || (raw.starts_with("http://") && parsed.host_str() == Some("localhost")))
            || parsed.host().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(invalid.into());
        }
        cmd.arg(parsed.as_str());
    }
    Ok(cmd)
}

#[derive(Default)]
pub struct Browser(Mutex<Option<Child>>);

impl Browser {
    pub fn open(
        &self,
        binary: &Path,
        host: &str,
        mode: &str,
        url: Option<&str>,
    ) -> Result<(), String> {
        let mut cmd = browser_command(binary, host, mode, url)?;
        let stderr = {
            let mut active = self.0.lock().unwrap();
            if active.is_some() {
                return Err("登录浏览器已在运行。".into());
            }
            let mut child = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("无法启动浏览器：{e}"))?;
            let stderr = child.stderr.take().unwrap();
            *active = Some(child);
            stderr
        };
        let mut detail = Vec::new();
        // Drain the pipe until exit while keeping a bounded diagnostic for the dialog.
        let mut reader = stderr;
        let mut buf = [0; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            detail.extend_from_slice(&buf[..n.min(8192 - detail.len())]);
        }
        let mut active = self.0.lock().unwrap();
        let status = active.take().unwrap().wait().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "浏览器退出（{status}）：{}",
                String::from_utf8_lossy(&detail).trim()
            ))
        }
    }

    pub fn stop(&self) {
        if let Some(child) = self.0.lock().unwrap().as_mut() {
            // Claudette handles SIGTERM by closing the browser tunnel.
            unsafe {
                libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(script: &str) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[test]
    fn failed_batchmode_returns_stderr_without_starting_doctor() {
        let report = diagnose(
            fixture("echo 'Host key verification failed.' >&2; exit 255"),
            Command::new("/missing-sidecar"),
        )
        .unwrap();
        assert!(!report.ssh_ok && !report.can_continue);
        assert_eq!(report.checks.len(), 1);
        assert_eq!(report.checks[0].status, "error");
        assert!(
            report.raw.contains("Host key verification failed.") && report.advice.contains("终端")
        );
    }

    #[test]
    fn doctor_preserves_raw_and_distinguishes_failure_warning_and_neutral_rows() {
        let report = diagnose(fixture("true"), fixture("printf 'claudette 0.3.0\n✓ helper     0.3.0\n✗ claude     missing\n! links      old browser\n  ssh        ssh -o BatchMode=yes\n'; echo 'more detail' >&2; exit 1")).unwrap();
        assert!(report.ssh_ok && !report.can_continue);
        assert_eq!(
            report
                .checks
                .iter()
                .map(|c| (c.label.as_str(), c.status))
                .collect::<Vec<_>>(),
            [
                ("SSH BatchMode", "ok"),
                ("helper", "ok"),
                ("claude", "error"),
                ("links", "warning")
            ]
        );
        assert_eq!(report.checks[2].detail, "missing");
        assert!(report.raw.contains("ssh -o BatchMode=yes") && report.raw.contains("more detail"));
        assert!(!report.advice.is_empty());
        let warning = diagnose(fixture("true"), fixture("echo '! 链接  系统浏览器'")).unwrap();
        assert!(warning.can_continue);
        let failure = diagnose(
            fixture("true"),
            fixture("echo 'invalid config' >&2; exit 1"),
        )
        .unwrap();
        assert_eq!(failure.checks.last().unwrap().status, "error");
        assert!(failure.raw.contains("invalid config"));
    }

    #[test]
    fn browser_honors_mode_and_only_passes_supported_urls_as_arguments() {
        let binary = Path::new("/fake/sidecar");
        for link in [
            None,
            Some("https://example.com/login"),
            Some("http://localhost:8080/oauth"),
        ] {
            let cmd = browser_command(binary, "vps", "installed", link).unwrap();
            assert_eq!(cmd.get_args().next().unwrap(), "+browser");
            if let Some(url) = link {
                assert_eq!(cmd.get_args().nth(1).unwrap(), url);
            }
            assert!(
                cmd.get_envs()
                    .any(|(k, v)| k == "CLAUDETTE_BROWSER" && v == Some("installed".as_ref()))
            );
            assert!(
                cmd.get_envs().any(
                    |(k, v)| k == "CLAUDETTE_FORWARD_CLAUDE_ENV" && v == Some("false".as_ref())
                )
            );
        }
        for url in [
            "http://localhost.example/login",
            "http://localhost@evil.test",
            "http://example.com",
            "file:///tmp",
            "javascript:alert(1)",
            "--help",
            "https://",
        ] {
            assert!(
                browser_command(binary, "vps", "managed", Some(url)).is_err(),
                "{url}"
            );
        }
        assert!(browser_command(binary, "vps", "none", None).is_err());
        assert!(browser_command(binary, "-x", "managed", None).is_err());
    }

    #[test]
    fn terminal_passes_valid_alias_as_data_and_refuses_invalid_host() {
        assert!(terminal_command("bad host").is_err());
        let cmd = terminal_command("user@my-vps").unwrap();
        assert_eq!(cmd.get_program(), "/usr/bin/osascript");
        assert_eq!(cmd.get_args().last().unwrap(), "user@my-vps");
        assert!(
            !cmd.get_args()
                .nth(1)
                .unwrap()
                .to_string_lossy()
                .contains("user@my-vps")
        );
    }
}
