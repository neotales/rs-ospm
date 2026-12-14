//! Offline process integration tests for `neotales-ospm-jbang-cli`.
#![cfg(feature = "jbang")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::PackageName;
use neotales_ospm_lang_tools::jbang::{Jbang, JbangAppRef, JbangError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-jbang-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("jbang");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("jbang.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, JbangError>) -> Result<T, JbangError> {
    for attempt in 0..20 {
        match f() {
            Err(JbangError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn jbang_app_operations_and_parsing() {
    assert!(JbangAppRef::new("hello@jbangdev").is_ok());
    assert!(JbangAppRef::new("-bad").is_err());

    let fake = FakeBin::new("hello = hello@jbangdev\n");
    let jbang = Jbang::with_executable(fake.path()).with_force(true);
    let app_ref = JbangAppRef::new("hello@jbangdev").unwrap();
    let name = PackageName::new("hello").unwrap();

    retry(|| jbang.install(&app_ref, Some(&name))).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "app",
            "install",
            "--force",
            "--name",
            "hello",
            "--",
            "hello@jbangdev"
        ]
    );

    let listed = retry(|| jbang.list()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].metadata["script"], "hello@jbangdev");
    assert!(retry(|| jbang.is_installed(&name)).unwrap());

    retry(|| jbang.uninstall(&name)).unwrap();
    assert_eq!(fake.args(), vec!["app", "uninstall", "--", "hello"]);

    let plain_fake = FakeBin::new("jbang\nvaelget-hi\n");
    let plain_jbang = Jbang::with_executable(plain_fake.path());
    let hi = PackageName::new("vaelget-hi").unwrap();
    assert!(retry(|| plain_jbang.is_installed(&hi)).unwrap());
}

#[test]
fn jbang_app_ref_rejects_unsafe_urls_unc_paths_and_exclamation() {
    for bad in [
        "http://example.test/app.java",
        "https://user:pass@example.test/app.java",
        "https://",
        r"\\server\share\app.java",
        "//server/share/app.java",
        "hello!world",
    ] {
        assert!(JbangAppRef::new(bad).is_err(), "{bad:?} should be rejected");
    }
    assert!(JbangAppRef::new("https://example.test/app.java").is_ok());
    assert!(JbangAppRef::new("org.example:tool:1.0.0").is_ok());
}
