//! Offline process integration tests for `neotales-ospm-winget-cli`.
#![cfg(feature = "winget-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_windows::winget_cli::{Winget, WingetError, WingetScope};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-winget-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("winget");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("winget.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, WingetError>) -> Result<T, WingetError> {
    for attempt in 0..20 {
        match f() {
            Err(WingetError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn winget_exact_id_scope_and_queries() {
    let fake = FakeBin::new("Name Version\n---- -------\nBurntSushi.ripgrep.MSVC 14.1.0\n");
    let winget = Winget::with_executable(fake.path())
        .with_scope(Some(WingetScope::User))
        .with_accept_agreements(true)
        .with_disable_interactivity(true);
    let pkg = PackageName::new("BurntSushi.ripgrep.MSVC").unwrap();

    retry(|| winget.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "install",
            "--exact",
            "--id",
            "BurntSushi.ripgrep.MSVC",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
            "--scope",
            "user"
        ]
    );

    retry(|| winget.install_version(&pkg, "14.1.0")).unwrap();
    assert!(
        fake.args()
            .ends_with(&["--version".to_owned(), "14.1.0".to_owned()])
    );

    retry(|| winget.update(&pkg)).unwrap();
    assert_eq!(fake.args()[0], "upgrade");

    retry(|| winget.remove(&pkg)).unwrap();
    assert_eq!(fake.args()[0], "uninstall");

    retry(|| winget.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["source", "update"]);

    assert!(retry(|| winget.is_installed(&pkg)).unwrap());
    let hits = retry(|| winget.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(hits.len(), 1);
    let listed = retry(|| winget.list("", &QueryOptions::default())).unwrap();
    assert_eq!(listed[0].version, "14.1.0");

    let real_table = FakeBin::new(
        "Name                    Id                      Version    Available  Source\n\
         ------------------------------------------------------------------------------\n\
         Visual Studio Code      Microsoft.VSCode        1.90.0     1.91.0     winget\n\
         No package found for foo\n",
    );
    let wg_table = Winget::with_executable(real_table.path());
    let vs = PackageName::new("Microsoft.VSCode").unwrap();
    assert!(retry(|| wg_table.is_installed(&vs)).unwrap());
    let foo = PackageName::new("foo").unwrap();
    assert!(!retry(|| wg_table.is_installed(&foo)).unwrap());
    let found = retry(|| wg_table.search("Code", &QueryOptions::default())).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Microsoft.VSCode");
    assert_eq!(found[0].version, "1.90.0");
}
