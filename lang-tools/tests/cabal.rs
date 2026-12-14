//! Offline process integration tests for `neotales-ospm-cabal-cli`.
#![cfg(feature = "cabal")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Search, UpdateSources,
};
use neotales_ospm_lang_tools::cabal::{Cabal, CabalError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-cabal-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("cabal");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("cabal.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, CabalError>) -> Result<T, CabalError> {
    for attempt in 0..20 {
        match f() {
            Err(CabalError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn cabal_operations_search_and_installdir_list() {
    let fake = FakeBin::new("hello 1.0.0.2\nshellcheck 0.10.0\n");
    let bin_dir = fake.dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(bin_dir.join("hello"), b"bin").unwrap();

    let cabal = Cabal::with_executable(fake.path())
        .with_install_dir(&bin_dir)
        .with_overwrite_always(true);
    let pkg = PackageName::new("hello").unwrap();

    retry(|| cabal.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["update"]);

    retry(|| cabal.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "install",
            &format!("--installdir={}", bin_dir.display()),
            "--overwrite-policy=always",
            "--",
            "hello"
        ]
    );

    retry(|| cabal.install_version(&pkg, "1.0.0.2")).unwrap();
    assert_eq!(fake.args().last().unwrap(), "hello-1.0.0.2");

    let hits = retry(|| cabal.search("hello", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["list", "--simple-output", "--", "hello"]);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].version, "1.0.0.2");

    assert!(cabal.is_installed(&pkg).unwrap());
    assert_eq!(cabal.list("", &QueryOptions::default()).unwrap().len(), 1);
    assert!(matches!(
        cabal.list("", &QueryOptions::new().with_version("1.0.0.2")),
        Err(CabalError::UnsupportedOption(key)) if key == "version"
    ));
}
