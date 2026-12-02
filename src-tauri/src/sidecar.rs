use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};

const PLATFORMS: [&str; 4] = [
    "claudette-darwin-arm64",
    "claudette-darwin-x64",
    "claudette-linux-arm64",
    "claudette-linux-x64",
];

pub fn locate(resource_dir: &Path, arch: &str) -> Result<PathBuf, String> {
    let selected = match arch {
        "aarch64" => PLATFORMS[0],
        "x86_64" => PLATFORMS[1],
        _ => return Err(format!("此架构不受支持：{arch}")),
    };
    let dir = resource_dir.join("claudette");
    for name in PLATFORMS {
        let file = dir.join(name);
        let metadata = fs::symlink_metadata(&file)
            .map_err(|_| format!("应用包缺少 {name}，请使用完整版本。"))?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!("应用包内的 {name} 不可执行。"));
        }
    }
    Ok(dir.join(selected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture(check: impl FnOnce(&Path)) {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let parent = std::env::temp_dir().join(format!("claudee-test-{}-{stamp}", std::process::id()));
        let dir = parent.join("claudette");
        fs::create_dir_all(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(parent.clone());
        for item in PLATFORMS {
            let file = dir.join(item);
            fs::write(&file, "fixture").unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        check(&parent);
    }

    #[test]
    fn selects_both_macos_architectures_with_shared_directory() {
        fixture(|p| {
            assert_eq!(locate(p, "aarch64").unwrap(), p.join("claudette/claudette-darwin-arm64"));
            assert_eq!(locate(p, "x86_64").unwrap(), p.join("claudette/claudette-darwin-x64"));
            assert!(locate(p, "unknown").is_err());
        });
    }

    #[test]
    fn refuses_missing_non_executable_and_linked_remote_helper() {
        fixture(|p| {
            let file = p.join("claudette/claudette-linux-x64");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(locate(p, "aarch64").unwrap_err().contains("不可执行"));
            fs::remove_file(&file).unwrap();
            assert!(locate(p, "aarch64").unwrap_err().contains("缺少"));
            std::os::unix::fs::symlink(p.join("claudette/claudette-darwin-arm64"), &file).unwrap();
            assert!(locate(p, "aarch64").is_err());
        });
    }
}
