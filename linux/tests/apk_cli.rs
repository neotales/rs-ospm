//! Offline process integration tests for `neotales-ospm-linux::apk_cli`.
#![cfg(feature = "apk-cli")]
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
use neotales_ospm_linux::apk_cli::{Apk, ApkError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-apk-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("apk");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("apk.stdout"), stdout).unwrap();
        fs::write(dir.join("apk.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, ApkError>) -> Result<T, ApkError> {
    for attempt in 0..20 {
        match f() {
            Err(ApkError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn apk_operations_and_queries() {
    let fake = FakeBin::new("curl-8.9.1-r0\nlibcurl-dev-8.9.1-r0\n", "", 0);
    let apk = Apk::with_executable(fake.path());
    let pkg = PackageName::new("curl").unwrap();

    retry(|| apk.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["add", "--", "curl"]);

    retry(|| apk.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "--", "curl"]);

    retry(|| apk.upgrade_all()).unwrap();
    assert_eq!(fake.args(), vec!["upgrade"]);

    retry(|| apk.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["del", "--", "curl"]);

    retry(|| apk.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["update"]);

    let listed = retry(|| apk.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["info", "-v"]);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].name, "curl");
    assert_eq!(listed[0].version, "8.9.1-r0");
    assert_eq!(listed[1].name, "libcurl-dev");
    assert_eq!(listed[1].version, "8.9.1-r0");
    assert!(retry(|| apk.is_installed(&pkg)).unwrap());

    let fake_search = FakeBin::new("curl-8.9.1-r0 - URL retrieval utility and library\n", "", 0);
    let apk_search = Apk::with_executable(fake_search.path());
    let hits = retry(|| apk_search.search("curl", &QueryOptions::default())).unwrap();
    assert_eq!(fake_search.args(), vec!["search", "-v", "--", "curl"]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "curl");
    assert_eq!(hits[0].version, "8.9.1-r0");
    assert_eq!(
        hits[0].metadata["description"],
        "URL retrieval utility and library"
    );
}

#[test]
fn apk_rejects_unsafe_inputs_and_redacts_stderr_credentials() {
    let fake = FakeBin::new(
        "",
        "fetch https://user:secret@dl-cdn.alpinelinux.org/alpine failed\n",
        1,
    );
    let apk = Apk::with_executable(fake.path());
    let pkg = PackageName::new("curl").unwrap();

    for bad in ["-bad", "   ", " curl", "curl ", " -bad", "curl|cat"] {
        assert!(
            matches!(
                apk.search(bad, &QueryOptions::default()),
                Err(ApkError::InvalidQuery)
            ),
            "accepted query {bad:?}"
        );
    }
    assert!(matches!(
        apk.list("   ", &QueryOptions::default()),
        Err(ApkError::InvalidQuery)
    ));
    assert!(matches!(
        apk.install_with_options(&pkg, &ActionOptions::new().with_flag("--no-cache&whoami")),
        Err(ApkError::InvalidQuery)
    ));
    assert!(matches!(
        apk.install_with_options(&pkg, &ActionOptions::new().with_flag("   ")),
        Err(ApkError::InvalidQuery)
    ));
    assert!(matches!(
        apk.install_with_options(&pkg, &ActionOptions::new().with_version("1.0")),
        Err(ApkError::UnsupportedOption(_))
    ));
    match retry(|| apk.install(&pkg)) {
        Err(ApkError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@dl-cdn.alpinelinux.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
    match retry(|| apk.update_sources()) {
        Err(ApkError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@dl-cdn.alpinelinux.org"));
        }
        other => panic!("expected update_sources CommandFailed, got {other:?}"),
    }
}

#[test]
fn apk_version_query_extra_rejection_and_installed_matching() {
    let fake = FakeBin::new(
        "curl-8.9.1-r0\ncurl-8.8.0-r0\ncurl-extra-1.0-r0\nlibcurl-8.9.1-r0\n",
        "",
        0,
    );
    let apk = Apk::with_executable(fake.path());

    let versioned =
        retry(|| apk.list("curl", &QueryOptions::new().with_version("8.8.0-r0"))).unwrap();
    assert_eq!(versioned.len(), 1);
    assert_eq!(versioned[0].name, "curl");
    assert_eq!(versioned[0].version, "8.8.0-r0");

    let search_fake = FakeBin::new(
        "curl-8.9.1-r0 - URL retrieval utility and library\ncurl-8.8.0-r0 - Older release\n",
        "",
        0,
    );
    let apk_search = Apk::with_executable(search_fake.path());
    let hits =
        retry(|| apk_search.search("curl", &QueryOptions::new().with_version("8.9.1-r0"))).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].version, "8.9.1-r0");

    let mut unsupported = QueryOptions::default();
    unsupported.extra.insert("custom".into(), Box::new(1_u32));
    assert!(matches!(
        apk.list("", &unsupported),
        Err(ApkError::UnsupportedOption(_))
    ));
    assert!(matches!(
        apk.search("curl", &unsupported),
        Err(ApkError::UnsupportedOption(_))
    ));

    let prefix_fake = FakeBin::new("curl-extra-1.0-r0\nlibcurl-8.9.1-r0\n", "", 0);
    let apk_prefix = Apk::with_executable(prefix_fake.path());
    let curl = PackageName::new("curl").unwrap();
    assert!(!retry(|| apk_prefix.is_installed(&curl)).unwrap());
    assert!(retry(|| apk_prefix.is_installed(&PackageName::new("libcurl").unwrap())).unwrap());
}
