//! Offline process integration tests for `neotales-ospm-dnf-cli`.
#![cfg(feature = "dnf-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, InstallFile, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update,
    UpdateSources,
};
use neotales_ospm_linux::dnf_cli::{Dnf, DnfError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(name: &str, stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-dnf-{}-{}-{}",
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

fn retry<T>(mut f: impl FnMut() -> Result<T, DnfError>) -> Result<T, DnfError> {
    for attempt in 0..20 {
        match f() {
            Err(DnfError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn dnf_operations_and_queries() {
    let fake = FakeBin::new(
        "dnf",
        "Installed Packages\nripgrep.x86_64 14.1.0 @updates\n",
        "",
        0,
    );
    let dnf = Dnf::with_executable(fake.path()).with_assume_yes(true);
    let pkg = PackageName::new("ripgrep").unwrap();

    retry(|| dnf.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "-y", "ripgrep"]);
    assert!(!fake.args().iter().any(|a| a == "--"));

    retry(|| dnf.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "-y", "ripgrep"]);

    retry(|| dnf.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["remove", "-y", "ripgrep"]);

    retry(|| dnf.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["makecache"]);

    assert!(retry(|| dnf.is_installed(&pkg)).unwrap());
    assert_eq!(fake.args(), vec!["list", "--installed", "ripgrep"]);
    assert_eq!(
        retry(|| dnf.list("", &QueryOptions::default()))
            .unwrap()
            .len(),
        1
    );

    let hits = retry(|| dnf.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "ripgrep.x86_64");
    assert_eq!(fake.args(), vec!["search", "ripgrep"]);
    assert!(!fake.args().iter().any(|a| a == "--"));

    assert!(matches!(
        dnf.search("--exclude=bad", &QueryOptions::default()),
        Err(DnfError::InvalidQuery)
    ));
    assert!(matches!(
        dnf.list("-y", &QueryOptions::default()),
        Err(DnfError::InvalidQuery)
    ));
    assert!(matches!(
        dnf.search("ripgrep", &QueryOptions::new().with_version("14.1.0")),
        Err(DnfError::UnsupportedOption(key)) if key == "version"
    ));

    let rpm = fake.dir.join("sample.rpm");
    fs::write(&rpm, b"rpm").unwrap();
    retry(|| dnf.install_file(&rpm)).unwrap();
    assert_eq!(fake.args()[..2], ["install", "-y"]);
    assert!(!fake.args().iter().any(|a| a == "--"));
    assert!(fake.args()[2].starts_with('/'));
}

#[test]
fn dnf_rejects_flag_like_list_and_search_queries_without_invoking_dnf() {
    let fake = FakeBin::new("dnf", "", "", 0);
    let dnf = Dnf::with_executable(fake.path());
    for query in ["-y", "--all", "-x"] {
        assert!(matches!(
            dnf.search(query, &QueryOptions::default()),
            Err(DnfError::InvalidQuery)
        ));
        assert!(matches!(
            dnf.list(query, &QueryOptions::default()),
            Err(DnfError::InvalidQuery)
        ));
    }
    assert!(!fake.exe.with_extension("args").exists());
}

#[test]
fn dnf_is_installed_does_not_false_match_subpackage_dot_prefix() {
    let fake = FakeBin::new(
        "dnf",
        "Installed Packages\nripgrep.plugin.x86_64 1.0.0 @updates\n",
        "",
        0,
    );
    let dnf = Dnf::with_executable(fake.path());
    let ripgrep = PackageName::new("ripgrep").unwrap();
    let plugin = PackageName::new("ripgrep.plugin").unwrap();
    assert!(!retry(|| dnf.is_installed(&ripgrep)).unwrap());
    assert!(retry(|| dnf.is_installed(&plugin)).unwrap());
}

#[test]
fn dnf_failed_command_redacts_stderr_credentials() {
    let fake = FakeBin::new(
        "dnf",
        "",
        "failed to fetch https://user:secret@mirror.example.org/repo\n",
        1,
    );
    let dnf = Dnf::with_executable(fake.path());
    match retry(|| dnf.update_sources()) {
        Err(DnfError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@mirror.example.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}
