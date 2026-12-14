//! Offline process integration tests for `neotales-ospm-composer-cli`.
#![cfg(feature = "composer")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_lang_tools::composer::{Composer, ComposerError, ComposerPackage};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-composer-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("composer");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("composer.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, ComposerError>) -> Result<T, ComposerError> {
    for attempt in 0..20 {
        match f() {
            Err(ComposerError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn composer_global_operations_and_json_list() {
    assert!(ComposerPackage::new("psy/psysh:^0.12").is_ok());
    assert!(ComposerPackage::new("badpkg").is_err());
    for invalid in [
        "psy/psysh:1.0(evil)",
        "psy/psysh:1.0;rm",
        "psy/psysh:1.0'x",
        "psy/psysh:1.0{",
        "psy/psysh:1.0?x",
        "psy/psysh:1.0*x",
    ] {
        assert!(
            ComposerPackage::new(invalid).is_err(),
            "accepted constraint {invalid:?}"
        );
    }

    let fake = FakeBin::new(
        r#"{"installed":[{"name":"psy/psysh","version":"v0.12.7","description":"PHP REPL"}]}"#,
    );
    let composer = Composer::with_executable(fake.path());
    let pkg = ComposerPackage::new("psy/psysh:^0.12").unwrap();

    retry(|| composer.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "global",
            "require",
            "--no-interaction",
            "--",
            "psy/psysh:^0.12"
        ]
    );

    retry(|| composer.update(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["global", "update", "--no-interaction", "--", "psy/psysh"]
    );

    retry(|| composer.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["global", "remove", "--no-interaction", "--", "psy/psysh"]
    );

    let listed = retry(|| composer.list()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "v0.12.7");
    assert!(retry(|| composer.is_installed(&pkg)).unwrap());

    let search_fake = FakeBin::new("psy/psysh A runtime developer console\n");
    let hits = retry(|| Composer::with_executable(search_fake.path()).search("psysh")).unwrap();
    assert_eq!(hits[0].name, "psy/psysh");
}
