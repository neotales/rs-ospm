//! Offline process integration tests for `neotales-ospm-scoop-cli`.
#![cfg(feature = "scoop-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_windows::scoop_cli::{Scoop, ScoopError, ScoopScope};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-scoop-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("scoop");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("scoop.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, ScoopError>) -> Result<T, ScoopError> {
    for attempt in 0..20 {
        match f() {
            Err(ScoopError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn scoop_scope_and_metacharacter_guards() {
    let fake =
        FakeBin::new("Installed apps:\n\nName    Version\n----    -------\nripgrep 14.1.0\n");
    let scoop = Scoop::with_executable(fake.path()).with_scope(ScoopScope::Global);
    let pkg = PackageName::new("ripgrep").unwrap();

    assert_eq!(
        Scoop::new().executable(),
        Path::new(if cfg!(windows) { "scoop.cmd" } else { "scoop" })
    );

    retry(|| scoop.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--global", "--", "ripgrep"]);

    retry(|| scoop.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["update", "--global", "--", "ripgrep"]);

    retry(|| scoop.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["uninstall", "--global", "--", "ripgrep"]);

    retry(|| scoop.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["update"]);

    assert!(retry(|| scoop.is_installed(&pkg)).unwrap());
    assert_eq!(fake.args(), vec!["list", "--", "ripgrep"]);
    assert_eq!(
        retry(|| scoop.list("", &QueryOptions::default()))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fake.args(), vec!["list"]);
    let hits = retry(|| scoop.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["search", "--", "ripgrep"]);
    assert_eq!(hits[0].version, "14.1.0");

    assert!(matches!(
        scoop.search("foo & calc", &QueryOptions::default()),
        Err(ScoopError::InvalidQuery)
    ));
    for query in ["foo(bar)", "foo's", "foo;bar", "/scope"] {
        assert!(matches!(
            scoop.search(query, &QueryOptions::default()),
            Err(ScoopError::InvalidQuery)
        ));
    }
}
