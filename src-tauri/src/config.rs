use crate::session::host_valid;
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use toml_edit::{DocumentMut, Item, Value};

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Config {
    pub host: Option<String>,
    pub browser: String,
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "无法确定用户主目录。".into())
}

fn config_path() -> Result<PathBuf, String> {
    Ok(home()?.join(".config/claudette/config.toml"))
}

fn parse_ssh_hosts(text: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        let Some(end) = line.find(|c: char| c.is_ascii_whitespace() || c == '=') else {
            continue;
        };
        if !line[..end].eq_ignore_ascii_case("host") {
            continue;
        }
        let values = line[end..]
            .trim_start()
            .trim_start_matches('=')
            .trim_start();
        let Some(parsed) = shlex::split(values) else {
            continue;
        };
        for host in parsed {
            if !host.contains(['*', '?', '!']) && host_valid(&host) && !hosts.contains(&host) {
                hosts.push(host);
            }
        }
    }
    hosts
}

fn read_document(path: &Path) -> Result<DocumentMut, String> {
    match fs::read_to_string(path) {
        Ok(text) => text
            .parse()
            .map_err(|error| format!("配置文件 {} 解析失败：{error}", path.display())),
        Err(error)
            if error.kind() == ErrorKind::NotFound && fs::symlink_metadata(path).is_err() =>
        {
            Ok(DocumentMut::new())
        }
        Err(error) => Err(format!("无法读取配置文件 {}：{error}", path.display())),
    }
}

fn field<'a>(document: &'a DocumentMut, name: &str) -> Result<Option<&'a str>, String> {
    match document.get(name) {
        None => Ok(None),
        Some(item) => {
            let text = item
                .as_str()
                .ok_or_else(|| format!("配置项 {name} 必须是字符串。"))?
                .trim();
            Ok((!text.is_empty()).then_some(text))
        }
    }
}

fn load_config(path: &Path) -> Result<Config, String> {
    let document = read_document(path)?;
    let host = field(&document, "host")?;
    if host.is_some_and(|host| !host_valid(host)) {
        return Err("配置中的 SSH 主机无效，请修正 host。".into());
    }
    let browser = field(&document, "browser")?.unwrap_or("none");
    if !matches!(browser, "managed" | "installed" | "none") {
        return Err("配置中的 browser 应为 managed、installed 或 none。".into());
    }
    Ok(Config {
        host: host.map(str::to_owned),
        browser: browser.to_owned(),
    })
}

fn set_field(document: &mut DocumentMut, key: &str, text: &str) -> Result<(), String> {
    let mut next = Value::from(text);
    if let Some(item) = document.get(key) {
        let previous = item
            .as_value()
            .ok_or_else(|| format!("配置项 {key} 必须是字符串。"))?;
        *next.decor_mut() = previous.decor().clone();
    }
    document[key] = Item::Value(next);
    Ok(())
}

fn save_config(path: &Path, host: &str, browser: &str) -> Result<(), String> {
    if !host_valid(host) {
        return Err("请输入有效的 SSH 主机或别名。".into());
    }
    if !matches!(browser, "managed" | "installed" | "none") {
        return Err("浏览器模式应为 managed、installed 或 none。".into());
    }
    let mut document = read_document(path)?;
    set_field(&mut document, "host", host)?;
    set_field(&mut document, "browser", browser)?;

    let path = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            fs::canonicalize(path).map_err(|error| format!("无法解析配置文件链接：{error}"))?
        }
        _ => path.to_path_buf(),
    };
    let parent = path.parent().ok_or("无效的配置文件路径。")?;
    fs::create_dir_all(parent).map_err(|error| format!("无法创建配置目录：{error}"))?;
    let previous_mode = match fs::metadata(&path) {
        Ok(metadata) => Some(metadata.permissions().mode() & 0o7777),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(format!("无法读取配置文件权限：{error}")),
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let temp = parent.join(format!(".config.toml-{}-{stamp}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|error| format!("无法创建临时配置文件：{error}"))?;
    let result = (|| -> std::io::Result<()> {
        if let Some(mode) = previous_mode {
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.write_all(document.to_string().as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, &path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| format!("无法保存配置文件：{error}"))
}

pub fn list_ssh_hosts() -> Result<Vec<String>, String> {
    let path = home()?.join(".ssh/config");
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse_ssh_hosts(&text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("无法读取 SSH 配置：{error}")),
    }
}

pub fn get_claudette_config() -> Result<Config, String> {
    load_config(&config_path()?)
}

pub fn save_claudette_config(host: String, browser: String) -> Result<(), String> {
    save_config(&config_path()?, &host, &browser)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("claudee-config-{}-{stamp}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn config(&self) -> PathBuf {
            self.0.join("config.toml")
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ssh_aliases_skip_patterns_negations_and_invalid_names() {
        let text = "# ignored\nHost foo *.example ?bad !deny bar\nhOsT=foo baz # note\nHost -bad bad;name\n HostName no\n";
        assert_eq!(parse_ssh_hosts(text), ["foo", "bar", "baz"]);
    }

    #[test]
    fn ssh_aliases_accept_quoted_names() {
        let text = "Host \"quoted\" 'single' plain \"wild*\" \"bad host\" # comment\n";
        assert_eq!(parse_ssh_hosts(text), ["quoted", "single", "plain"]);
    }

    #[test]
    fn config_round_trip_preserves_comments_other_fields_and_mode() {
        let fixture = Fixture::new();
        let path = fixture.config();
        let source = "# keep this\nhost = 'old' # host note\nbrowser = \"installed\" # browser note\nremote_claude = \"/usr/bin/claude\"\n";
        fs::write(&path, source).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        save_config(&path, "alice@server", "managed").unwrap();
        assert_eq!(
            load_config(&path).unwrap(),
            Config {
                host: Some("alice@server".into()),
                browser: "managed".into()
            }
        );
        let saved = fs::read_to_string(&path).unwrap();
        for retained in [
            "# keep this",
            "# host note",
            "# browser note",
            "remote_claude = \"/usr/bin/claude\"",
        ] {
            assert!(saved.contains(retained), "{saved}");
        }
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn config_missing_empty_and_invalid_values() {
        let fixture = Fixture::new();
        let path = fixture.config();
        assert_eq!(
            load_config(&path).unwrap(),
            Config {
                host: None,
                browser: "none".into()
            }
        );
        fs::write(&path, "host = '   '\nbrowser = ''\n").unwrap();
        assert_eq!(
            load_config(&path).unwrap(),
            Config {
                host: None,
                browser: "none".into()
            }
        );
        fs::write(&path, "host = 'bad host'\n").unwrap();
        assert!(load_config(&path).is_err());
        fs::write(&path, "browser = 'other'\n").unwrap();
        assert!(load_config(&path).is_err());
        for (host, browser) in [("-o", "none"), ("valid", "invalid"), ("", "none")] {
            let original = fs::read(&path).unwrap();
            assert!(save_config(&path, host, browser).is_err());
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        fs::write(&path, "malformed = [\n").unwrap();
        let original = fs::read(&path).unwrap();
        assert!(save_config(&path, "valid", "none").is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(&path).unwrap();
        save_config(&path, "server", "none").unwrap();
        assert_eq!(load_config(&path).unwrap().host.as_deref(), Some("server"));
    }

    #[test]
    fn existing_symlink_target_is_updated() {
        let fixture = Fixture::new();
        let target = fixture.0.join("actual.toml");
        fs::write(&target, "host = 'before'\n").unwrap();
        std::os::unix::fs::symlink(&target, fixture.config()).unwrap();
        save_config(&fixture.config(), "after", "none").unwrap();
        assert!(
            fs::symlink_metadata(fixture.config())
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(load_config(&target).unwrap().host.as_deref(), Some("after"));
    }
}
