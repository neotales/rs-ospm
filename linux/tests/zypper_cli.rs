//! Offline process integration tests for `neotales-ospm-linux::zypper_cli`.
#![cfg(feature = "zypper-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update,
    UpdateSources,
};
use neotales_ospm_linux::zypper_cli::{Zypper, ZypperError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-zypper-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("zypper");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("zypper.stdout"), stdout).unwrap();
        fs::write(dir.join("zypper.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, ZypperError>) -> Result<T, ZypperError> {
    for attempt in 0..20 {
        match f() {
            Err(ZypperError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn zypper_operations_and_queries() {
    let packages_stdout = "\
Loading repository data...
Reading installed packages...
S  | Repository | Name | Version   | Arch
---+------------+------+-----------+-------
i+ | repo-oss   | curl | 8.6.0-1.1 | x86_64
";
    let fake = FakeBin::new(packages_stdout, "", 0);
    let pkg = PackageName::new("curl").unwrap();

    // Default Zypper omits --non-interactive.
    let zypper_default = Zypper::with_executable(fake.path());
    retry(|| zypper_default.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "curl"]);

    let zypper = Zypper::with_executable(fake.path()).with_non_interactive(true);
    retry(|| zypper.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["--non-interactive", "install", "--", "curl"]
    );

    retry(|| zypper.update(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["--non-interactive", "update", "--", "curl"]
    );

    retry(|| zypper.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["--non-interactive", "remove", "--", "curl"]
    );

    retry(|| zypper.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["--non-interactive", "refresh"]);

    let listed = retry(|| zypper.list("", &QueryOptions::default())).unwrap();
    assert_eq!(
        fake.args(),
        vec!["--non-interactive", "packages", "--installed-only"]
    );
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "curl");
    assert_eq!(listed[0].version, "8.6.0-1.1");
    assert_eq!(listed[0].metadata["repository"], "repo-oss");
    assert_eq!(listed[0].metadata["arch"], "x86_64");
    assert!(retry(|| zypper.is_installed(&pkg)).unwrap());

    let search_stdout = "\
S | Name | Summary                                | Type
--+------+----------------------------------------+--------
  | curl | A Tool for Transferring Data from URLs | package
";
    let fake_search = FakeBin::new(search_stdout, "", 0);
    let zypper_search = Zypper::with_executable(fake_search.path());
    let hits = retry(|| zypper_search.search("curl", &QueryOptions::default())).unwrap();
    assert_eq!(fake_search.args(), vec!["search", "--", "curl"]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "curl");
    assert_eq!(
        hits[0].metadata["description"],
        "A Tool for Transferring Data from URLs"
    );
    assert_eq!(hits[0].metadata["type"], "package");

    let details_stdout = "\
S  | Name | Type    | Version   | Arch   | Repository
---+------+---------+-----------+--------+-----------
   | curl | package | 8.6.0-1.1 | x86_64 | repo-oss
   | curl | package | 8.5.0-1.0 | x86_64 | repo-old
";
    let fake_details = FakeBin::new(details_stdout, "", 0);
    let zypper_details = Zypper::with_executable(fake_details.path());
    let version_opts = QueryOptions::new().with_version("8.6.0-1.1");
    let versioned = retry(|| zypper_details.search("curl", &version_opts)).unwrap();
    assert_eq!(fake_details.args(), vec!["search", "-s", "--", "curl"]);
    assert_eq!(versioned.len(), 1);
    assert_eq!(versioned[0].version, "8.6.0-1.1");
    assert_eq!(versioned[0].metadata["repository"], "repo-oss");

    let empty_search = FakeBin::new("No matching items found.\n", "", 104);
    let zypper_empty = Zypper::with_executable(empty_search.path());
    assert!(
        retry(|| zypper_empty.search("nonexistent", &QueryOptions::default()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zypper_rejects_unsafe_inputs_and_redacts_stderr_credentials() {
    let fake = FakeBin::new(
        "",
        "repo access failed: https://user:secret@download.opensuse.org/tumbleweed\n",
        4,
    );
    let zypper = Zypper::with_executable(fake.path());
    let pkg = PackageName::new("curl").unwrap();

    for bad in ["-bad", "   ", " curl", "curl ", " -bad", "curl;id"] {
        assert!(
            matches!(
                zypper.search(bad, &QueryOptions::default()),
                Err(ZypperError::InvalidQuery)
            ),
            "accepted query {bad:?}"
        );
    }
    assert!(matches!(
        zypper.list("   ", &QueryOptions::default()),
        Err(ZypperError::InvalidQuery)
    ));
    assert!(matches!(
        zypper.install_with_options(&pkg, &ActionOptions::new().with_flag("--bad|flag")),
        Err(ZypperError::InvalidQuery)
    ));
    assert!(matches!(
        zypper.install_with_options(&pkg, &ActionOptions::new().with_flag("   ")),
        Err(ZypperError::InvalidQuery)
    ));
    assert!(matches!(
        zypper.install_with_options(&pkg, &ActionOptions::new().with_version("1.0")),
        Err(ZypperError::UnsupportedOption(_))
    ));
    match retry(|| zypper.install(&pkg)) {
        Err(ZypperError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@download.opensuse.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
    match retry(|| zypper.update_sources()) {
        Err(ZypperError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@download.opensuse.org"));
        }
        other => panic!("expected update_sources CommandFailed, got {other:?}"),
    }

    let mut unsupported = QueryOptions::default();
    unsupported.extra.insert("custom".into(), Box::new(1_u32));
    assert!(matches!(
        zypper.list("", &unsupported),
        Err(ZypperError::UnsupportedOption(_))
    ));
    assert!(matches!(
        zypper.search("curl", &unsupported),
        Err(ZypperError::UnsupportedOption(_))
    ));
}
