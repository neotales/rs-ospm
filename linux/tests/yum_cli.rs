//! Offline process integration tests for `neotales-ospm-yum-cli`.
#![cfg(feature = "yum-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_linux::yum_cli::{Yum, YumError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(name: &str, stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-yum-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(name);
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join(format!("{name}.stdout")), stdout).unwrap();
        fs::write(dir.join(format!("{name}.stderr")), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, YumError>) -> Result<T, YumError> {
    for attempt in 0..20 {
        match f() {
            Err(YumError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn yum_operations_and_queries() {
    let fake = FakeBin::new(
        "yum",
        "Loaded plugins: fastestmirror\nInstalled Packages\ncurl.x86_64 7.76.1 @baseos\n",
        "",
        0,
    );
    let yum = Yum::with_executable(fake.path()).with_assume_yes(true);
    let pkg = PackageName::new("curl").unwrap();

    retry(|| yum.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "-y", "curl"]);
    assert!(!fake.args().iter().any(|a| a == "--"));

    retry(|| yum.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["update", "-y", "curl"]);

    retry(|| yum.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["remove", "-y", "curl"]);

    retry(|| yum.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["makecache"]);

    assert!(retry(|| yum.is_installed(&pkg)).unwrap());
    assert_eq!(fake.args(), vec!["list", "installed", "curl"]);
    let items = retry(|| yum.list("", &QueryOptions::default())).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].version, "7.76.1");

    let hits = retry(|| yum.search("curl", &QueryOptions::default())).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(fake.args(), vec!["search", "curl"]);
    assert!(!fake.args().iter().any(|a| a == "--"));
    assert!(matches!(
        yum.search("curl & id", &QueryOptions::default()),
        Err(YumError::InvalidQuery)
    ));
    assert!(matches!(
        yum.search("curl", &QueryOptions::new().with_version("7.76.1")),
        Err(YumError::UnsupportedOption(key)) if key == "version"
    ));
}

#[test]
fn yum_rejects_flag_like_list_and_search_queries_without_invoking_yum() {
    let fake = FakeBin::new("yum", "", "", 0);
    let yum = Yum::with_executable(fake.path());
    for query in ["-y", "--all", "-x"] {
        assert!(matches!(
            yum.search(query, &QueryOptions::default()),
            Err(YumError::InvalidQuery)
        ));
        assert!(matches!(
            yum.list(query, &QueryOptions::default()),
            Err(YumError::InvalidQuery)
        ));
    }
    assert!(!fake.exe.with_extension("args").exists());
}

#[test]
fn yum_failed_command_redacts_stderr_credentials() {
    let fake = FakeBin::new(
        "yum",
        "",
        "failed to fetch https://user:secret@mirror.example.org/repo\n",
        1,
    );
    let yum = Yum::with_executable(fake.path());
    match retry(|| yum.update_sources()) {
        Err(YumError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@mirror.example.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}
