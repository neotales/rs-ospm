//! Offline process integration tests for `neotales-ospm-luarocks-cli`.
#![cfg(feature = "luarocks")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search};
use neotales_ospm_lang_tools::luarocks::{LuaRocks, LuaRocksError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-luarocks-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("luarocks");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("luarocks.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, LuaRocksError>) -> Result<T, LuaRocksError> {
    for attempt in 0..20 {
        match f() {
            Err(LuaRocksError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn luarocks_operations_and_porcelain_parsing() {
    let fake =
        FakeBin::new("inspect\t3.1.3-0\tinstalled\t/home/dev/.luarocks/lib/luarocks/rocks-5.4\n");
    let rocks = LuaRocks::with_executable(fake.path()).with_local(true);
    let pkg = PackageName::new("inspect").unwrap();

    retry(|| rocks.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--local", "--", "inspect"]);

    retry(|| rocks.install_version(&pkg, "3.1.3-0")).unwrap();
    assert_eq!(
        fake.args(),
        vec!["install", "--local", "--", "inspect", "3.1.3-0"]
    );

    retry(|| rocks.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["remove", "--local", "--", "inspect"]);

    let listed = retry(|| rocks.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["list", "--local", "--porcelain"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "3.1.3-0");
    assert_eq!(listed[0].metadata["status"], "installed");
    assert!(retry(|| rocks.is_installed(&pkg)).unwrap());

    let hits = retry(|| rocks.search("inspect", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["search", "--porcelain", "--", "inspect"]);
    assert_eq!(hits.len(), 1);
}
