//! Offline process integration tests for `neotales-ospm-uv-tool`.
#![cfg(feature = "uv")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{Install, IsInstalled, List, PackageName, QueryOptions, Remove, Update};
use neotales_ospm_lang_tools::uv::{UvError, UvTool};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-uv-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("uv");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("uv.stdout"), stdout).unwrap();
        Self { dir, exe }
    }

    fn path(&self) -> &Path {
        &self.exe
    }

    fn args(&self) -> Vec<String> {
        fs::read_to_string(format!("{}.args", self.exe.display()))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for FakeBin {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn retry<T>(mut f: impl FnMut() -> Result<T, UvError>) -> Result<T, UvError> {
    for attempt in 0..20 {
        match f() {
            Err(UvError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn uv_tool_install_upgrade_list_and_pep503_check() {
    let fake = FakeBin::new("my-tool v1.2.3\n- my-tool\n- my-helper\n");
    let uv = UvTool::with_executable(fake.path());
    let pkg = PackageName::new("My_Tool").unwrap();

    retry(|| uv.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["tool", "install", "--", "My_Tool"]);

    retry(|| uv.install_version(&pkg, "1.2.3")).unwrap();
    assert_eq!(fake.args(), vec!["tool", "install", "--", "My_Tool==1.2.3"]);

    retry(|| uv.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["tool", "upgrade", "--", "My_Tool"]);

    retry(|| uv.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["tool", "uninstall", "--", "My_Tool"]);

    let listed = retry(|| uv.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["tool", "list"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "1.2.3");
    assert_eq!(listed[0].metadata["commands"], "my-tool, my-helper");
    assert!(retry(|| uv.is_installed(&pkg)).unwrap());
}
