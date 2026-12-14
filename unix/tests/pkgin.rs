//! Offline process integration tests for `neotales-ospm-unix::pkgin`.
#![cfg(feature = "pkgin")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search,
    UpdateSources,
};
use neotales_ospm_unix::pkgin::{Pkgin, PkginError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-pkgin-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pkgin");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("pkgin.stdout"), stdout).unwrap();
        fs::write(dir.join("pkgin.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, PkginError>) -> Result<T, PkginError> {
    for attempt in 0..20 {
        match f() {
            Err(PkginError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn pkgin_operations_assume_yes_flags_and_queries() {
    let fake = FakeBin::new(
        "ripgrep-14.1.0       Fast line-oriented search tool\n",
        "",
        0,
    );
    let pkgin = Pkgin::with_executable(fake.path());
    let pkg = PackageName::new("ripgrep").unwrap();

    // Default Pkgin does not pass -y.
    retry(|| pkgin.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "ripgrep"]);

    retry(|| pkgin.upgrade_all()).unwrap();
    assert_eq!(fake.args(), vec!["upgrade"]);

    retry(|| pkgin.full_upgrade()).unwrap();
    assert_eq!(fake.args(), vec!["full-upgrade"]);

    retry(|| pkgin.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["remove", "ripgrep"]);

    retry(|| pkgin.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["update"]);

    retry(|| pkgin.install_with_options(&pkg, &ActionOptions::new().with_flag("-n"))).unwrap();
    assert_eq!(fake.args(), vec!["-n", "install", "ripgrep"]);

    // Explicit with_assume_yes(true) passes -y before flags and subcommand.
    let pkgin_yes = Pkgin::with_executable(fake.path()).with_assume_yes(true);
    retry(|| pkgin_yes.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["-y", "install", "ripgrep"]);

    retry(|| pkgin_yes.install_with_options(&pkg, &ActionOptions::new().with_flag("-n"))).unwrap();
    assert_eq!(fake.args(), vec!["-y", "-n", "install", "ripgrep"]);

    retry(|| pkgin_yes.upgrade_all()).unwrap();
    assert_eq!(fake.args(), vec!["-y", "upgrade"]);

    retry(|| pkgin_yes.full_upgrade()).unwrap();
    assert_eq!(fake.args(), vec!["-y", "full-upgrade"]);

    retry(|| pkgin_yes.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["-y", "remove", "ripgrep"]);

    retry(|| pkgin_yes.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["-y", "update"]);

    let listed = retry(|| pkgin.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["list"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "ripgrep");
    assert_eq!(listed[0].version, "14.1.0");
    assert_eq!(
        listed[0].metadata["description"],
        "Fast line-oriented search tool"
    );
    assert!(retry(|| pkgin.is_installed(&pkg)).unwrap());

    let fake_search = FakeBin::new(
        "ripgrep-14.1.0  =  Fast line-oriented search tool\n\n=: package is installed and up-to-date\n",
        "",
        0,
    );
    let pkgin_search = Pkgin::with_executable(fake_search.path());
    let hits =
        retry(|| pkgin_search.search("ripgrep", &QueryOptions::new().with_flag("-V"))).unwrap();
    assert_eq!(fake_search.args(), vec!["-V", "search", "ripgrep"]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "ripgrep");
    assert_eq!(hits[0].version, "14.1.0");
    assert_eq!(
        hits[0].metadata["description"],
        "Fast line-oriented search tool"
    );
}

#[test]
fn pkgin_rejects_unsafe_inputs_and_redacts_stderr_credentials() {
    let fake = FakeBin::new(
        "",
        "download failed from https://user:secret@cdn.netbsd.org/pub\n",
        1,
    );
    let pkgin = Pkgin::with_executable(fake.path());
    let pkg = PackageName::new("curl").unwrap();

    for bad in ["-flag", "   ", " curl", "curl ", " -flag", "curl;rm"] {
        assert!(
            matches!(
                pkgin.search(bad, &QueryOptions::default()),
                Err(PkginError::InvalidQuery)
            ),
            "accepted query {bad:?}"
        );
    }
    assert!(matches!(
        pkgin.list("   ", &QueryOptions::default()),
        Err(PkginError::InvalidQuery)
    ));
    for bad_flag in [
        "--bad&flag",
        "   ",
        "remove",
        "autoremove",
        "--",
        "-",
        " -V",
        "-c foo",
    ] {
        assert!(
            matches!(
                pkgin.list("", &QueryOptions::new().with_flag(bad_flag)),
                Err(PkginError::InvalidQuery)
            ),
            "list accepted flag {bad_flag:?}"
        );
        assert!(
            matches!(
                pkgin.search("ripgrep", &QueryOptions::new().with_flag(bad_flag)),
                Err(PkginError::InvalidQuery)
            ),
            "search accepted flag {bad_flag:?}"
        );
        assert!(
            matches!(
                pkgin.install_with_options(&pkg, &ActionOptions::new().with_flag(bad_flag)),
                Err(PkginError::InvalidQuery)
            ),
            "install accepted flag {bad_flag:?}"
        );
    }
    assert!(matches!(
        pkgin.install_with_options(&pkg, &ActionOptions::new().with_version("1.0")),
        Err(PkginError::UnsupportedOption(_))
    ));
    match retry(|| pkgin.install(&pkg)) {
        Err(PkginError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@cdn.netbsd.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}

#[test]
fn pkgin_version_filter_and_extra_option_rejection() {
    let fake = FakeBin::new(
        "ripgrep-14.1.0       Fast line-oriented search tool\n\
         git-2.45.0           Distributed version control\n",
        "",
        0,
    );
    let pkgin = Pkgin::with_executable(fake.path());

    let matched = retry(|| pkgin.list("", &QueryOptions::new().with_version("14.1.0"))).unwrap();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].name, "ripgrep");

    let none = retry(|| pkgin.list("", &QueryOptions::new().with_version("9.9.9"))).unwrap();
    assert!(none.is_empty());

    let rejected = QueryOptions::new().with_extra("unknown", Box::new(true));
    assert!(matches!(
        pkgin.list("", &rejected),
        Err(PkginError::UnsupportedOption(key)) if key == "unknown"
    ));
    assert!(matches!(
        pkgin.search("ripgrep", &rejected),
        Err(PkginError::UnsupportedOption(key)) if key == "unknown"
    ));
    let action = ActionOptions::new().with_extra("unknown", Box::new(true));
    let pkg = PackageName::new("ripgrep").unwrap();
    assert!(matches!(
        pkgin.install_with_options(&pkg, &action),
        Err(PkginError::UnsupportedOption(key)) if key == "unknown"
    ));
}
