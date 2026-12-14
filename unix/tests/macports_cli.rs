//! Offline process integration tests for `neotales-ospm-macports-cli`.
#![cfg(feature = "macports-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_unix::macports_cli::{MacPorts, MacPortsError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-port-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("port");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("port.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, MacPortsError>) -> Result<T, MacPortsError> {
    for attempt in 0..20 {
        match f() {
            Err(MacPortsError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn macports_operations_and_queries() {
    let fake = FakeBin::new(
        "The following ports are currently installed:\n  ripgrep @14.1.0_0 (active)\n",
    );
    let mp = MacPorts::with_executable(fake.path());
    let pkg = PackageName::new("ripgrep").unwrap();

    retry(|| mp.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "ripgrep"]);

    retry(|| mp.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "--", "ripgrep"]);

    retry(|| mp.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["uninstall", "--", "ripgrep"]);

    retry(|| mp.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["sync"]);
    retry(|| mp.selfupdate()).unwrap();
    assert_eq!(fake.args(), vec!["selfupdate"]);

    let listed = retry(|| mp.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["installed"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "14.1.0_0");
    assert!(retry(|| mp.is_installed(&pkg)).unwrap());

    let fake_search = FakeBin::new("ripgrep\t14.1.0\tsysutils\tFast search tool\n");
    let mp_search = MacPorts::with_executable(fake_search.path());
    let hits = retry(|| mp_search.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(
        fake_search.args(),
        vec!["search", "--line", "--", "ripgrep"]
    );
    assert_eq!(hits[0].name, "ripgrep");
    assert_eq!(hits[0].version, "14.1.0");
    assert_eq!(hits[0].metadata["categories"], "sysutils");
    assert_eq!(hits[0].metadata["description"], "Fast search tool");

    let all_pseudo = PackageName::new("all").unwrap();
    assert!(matches!(
        mp.remove(&all_pseudo),
        Err(MacPortsError::InvalidQuery)
    ));
}
