//! Offline process integration tests for `neotales-ospm-unix::freebsd_pkg`.
#![cfg(feature = "freebsd-pkg")]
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
use neotales_ospm_unix::freebsd_pkg::{FreebsdPkg, FreebsdPkgError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-pkg-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pkg");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        let staged = dir.join("pkg.staged");
        fs::write(&staged, script).unwrap();
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(&staged, &exe).unwrap();
        fs::write(dir.join("pkg.stdout"), stdout).unwrap();
        fs::write(dir.join("pkg.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, FreebsdPkgError>) -> Result<T, FreebsdPkgError> {
    for attempt in 0..20 {
        match f() {
            Err(FreebsdPkgError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn freebsd_pkg_lifecycle_and_argument_vectors() {
    let fake = FakeBin::new("", "", 0);
    let pkg = FreebsdPkg::with_executable(fake.path());
    let name = PackageName::new("ripgrep").unwrap();

    retry(|| pkg.install(&name)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "ripgrep"]);

    retry(|| pkg.remove(&name)).unwrap();
    assert_eq!(fake.args(), vec!["delete", "--", "ripgrep"]);

    retry(|| pkg.update(&name)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "--", "ripgrep"]);

    retry(|| pkg.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["update"]);

    let yes = FreebsdPkg::with_executable(fake.path()).with_assume_yes(true);
    retry(|| yes.install(&name)).unwrap();
    assert_eq!(fake.args(), vec!["install", "-y", "--", "ripgrep"]);
    retry(|| yes.remove(&name)).unwrap();
    assert_eq!(fake.args(), vec!["delete", "-y", "--", "ripgrep"]);
    retry(|| yes.update(&name)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "-y", "--", "ripgrep"]);

    retry(|| yes.install_with_options(&name, &ActionOptions::new().with_flag("-f"))).unwrap();
    assert_eq!(fake.args(), vec!["install", "-y", "-f", "--", "ripgrep"]);
}

#[test]
fn freebsd_pkg_accessors_rootdir_and_sudo_command() {
    let pkg = FreebsdPkg::new()
        .with_rootdir("/alt/root")
        .with_assume_yes(true)
        .with_timeout(Duration::from_secs(5))
        .with_sudo(true);
    assert_eq!(pkg.executable(), Path::new("pkg"));
    assert_eq!(pkg.rootdir(), Some(Path::new("/alt/root")));
    assert!(pkg.assume_yes());
    assert!(pkg.sudo());
    assert_eq!(pkg.timeout(), Duration::from_secs(5));
    let command = pkg.command();
    assert_eq!(command.get_program(), "sudo");
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args,
        vec![
            std::ffi::OsStr::new("--"),
            std::ffi::OsStr::new("pkg"),
            std::ffi::OsStr::new("--rootdir"),
            std::ffi::OsStr::new("/alt/root"),
        ]
    );

    let fake = FakeBin::new("ripgrep\t14.1.0\n", "", 0);
    let rooted = FreebsdPkg::with_executable(fake.path()).with_rootdir("/alt/root");
    let listed = retry(|| rooted.list("", &QueryOptions::default())).unwrap();
    assert_eq!(
        fake.args(),
        vec!["--rootdir", "/alt/root", "query", "%n\t%v"]
    );
    assert_eq!(listed.len(), 1);
}

#[test]
fn freebsd_pkg_query_list_is_installed_search_and_filters() {
    let fake = FakeBin::new(
        "ripgrep\t14.1.0\n\
         git\t2.45.0\n",
        "",
        0,
    );
    let pkg = FreebsdPkg::with_executable(fake.path());
    let name = PackageName::new("ripgrep").unwrap();

    let listed = retry(|| pkg.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["query", "%n\t%v"]);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].name, "ripgrep");
    assert_eq!(listed[0].version, "14.1.0");
    assert!(retry(|| pkg.is_installed(&name)).unwrap());
    let missing = PackageName::new("nope").unwrap();
    assert!(!retry(|| pkg.is_installed(&missing)).unwrap());

    let exact = retry(|| pkg.list("", &QueryOptions::new().with_version("14.1.0"))).unwrap();
    assert_eq!(exact.len(), 1);
    assert_eq!(exact[0].name, "ripgrep");
    let none = retry(|| pkg.list("", &QueryOptions::new().with_version("9.9.9"))).unwrap();
    assert!(none.is_empty());
    let filtered = retry(|| pkg.list("rip", &QueryOptions::default())).unwrap();
    assert_eq!(filtered.len(), 1);

    let search_fake = FakeBin::new(
        "ripgrep-14.1.0\n\
         ripgrep-all-0.10.6\n",
        "",
        0,
    );
    let searcher = FreebsdPkg::with_executable(search_fake.path());
    let hits = retry(|| searcher.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(
        search_fake.args(),
        vec!["search", "-i", "-q", "-S", "name", "--", "ripgrep"]
    );
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].name, "ripgrep");
    assert_eq!(hits[0].version, "14.1.0");
    assert_eq!(hits[1].name, "ripgrep-all");
    assert_eq!(hits[1].version, "0.10.6");
    let versioned =
        retry(|| searcher.search("ripgrep", &QueryOptions::new().with_version("0.10.6"))).unwrap();
    assert_eq!(versioned.len(), 1);
    assert_eq!(versioned[0].name, "ripgrep-all");

    let python_fake = FakeBin::new("py311-pip-24.0\n", "", 0);
    let python_searcher = FreebsdPkg::with_executable(python_fake.path());
    let python_hits = retry(|| python_searcher.search("py311", &QueryOptions::default())).unwrap();
    assert_eq!(python_hits.len(), 1);
    assert_eq!(python_hits[0].name, "py311-pip");
    assert_eq!(python_hits[0].version, "24.0");

    let flagged = retry(|| {
        searcher.search(
            "ripgrep",
            &QueryOptions::new().with_flag("--repository=pkg"),
        )
    })
    .unwrap();
    assert_eq!(
        search_fake.args(),
        vec![
            "search",
            "--repository=pkg",
            "-i",
            "-q",
            "-S",
            "name",
            "--",
            "ripgrep"
        ]
    );
    assert_eq!(flagged.len(), 2);
}

#[test]
fn freebsd_pkg_search_empty_success_and_nonzero_failure_are_distinct() {
    let empty_fake = FakeBin::new("", "", 0);
    let empty_pkg = FreebsdPkg::with_executable(empty_fake.path());
    let hits = retry(|| empty_pkg.search("nothing-matches", &QueryOptions::default())).unwrap();
    assert!(hits.is_empty());
    assert_eq!(
        empty_fake.args(),
        vec!["search", "-i", "-q", "-S", "name", "--", "nothing-matches"]
    );

    // Upstream `pkg search` exits 1 with empty stdout and stderr on no match.
    let no_match_fake = FakeBin::new("", "", 1);
    let no_match_pkg = FreebsdPkg::with_executable(no_match_fake.path());
    let no_hits =
        retry(|| no_match_pkg.search("nothing-matches", &QueryOptions::default())).unwrap();
    assert!(no_hits.is_empty());
    assert_eq!(
        no_match_fake.args(),
        vec!["search", "-i", "-q", "-S", "name", "--", "nothing-matches"]
    );

    let failing = FakeBin::new("", "repository catalog unavailable\n", 1);
    let failing_pkg = FreebsdPkg::with_executable(failing.path());
    let error = retry(|| failing_pkg.search("ripgrep", &QueryOptions::default())).unwrap_err();
    match error {
        FreebsdPkgError::CommandFailed { stderr, .. } => {
            assert!(
                String::from_utf8_lossy(&stderr).contains("catalog unavailable"),
                "unexpected stderr: {stderr:?}"
            );
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}

#[test]
fn freebsd_pkg_search_preserves_regex_matches() {
    let regex_fake = FakeBin::new("ripgrep-14.1.1\n", "", 0);
    let regex_pkg = FreebsdPkg::with_executable(regex_fake.path());
    let hits = retry(|| regex_pkg.search("ripgr.p", &QueryOptions::default())).unwrap();
    assert_eq!(
        regex_fake.args(),
        vec!["search", "-i", "-q", "-S", "name", "--", "ripgr.p"]
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "ripgrep");
    assert_eq!(hits[0].version, "14.1.1");
}

#[test]
fn freebsd_pkg_search_operational_failures_are_errors() {
    // Exit 1 with stderr is an operational failure, not a no-match result.
    let stderr_fail = FakeBin::new("", "pkg: Repository FreeBSD cannot be opened\n", 1);
    let stderr_pkg = FreebsdPkg::with_executable(stderr_fail.path());
    let error = retry(|| stderr_pkg.search("ripgrep", &QueryOptions::default())).unwrap_err();
    match error {
        FreebsdPkgError::CommandFailed { status, stderr } => {
            assert_eq!(status.code(), Some(1));
            assert!(
                String::from_utf8_lossy(&stderr).contains("Repository FreeBSD cannot be opened"),
                "unexpected stderr: {stderr:?}"
            );
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }

    // Exit code other than 1 with empty stderr is still an operational failure.
    let code_fail = FakeBin::new("", "", 70);
    let code_pkg = FreebsdPkg::with_executable(code_fail.path());
    let error = retry(|| code_pkg.search("ripgrep", &QueryOptions::default())).unwrap_err();
    match error {
        FreebsdPkgError::CommandFailed { status, .. } => {
            assert_eq!(status.code(), Some(70));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}

#[test]
fn freebsd_pkg_rejects_unsafe_inputs_and_redacts_stderr() {
    let fake = FakeBin::new(
        "",
        "download failed from https://user:secret@pkg.freebsd.org/catalog\n",
        1,
    );
    let pkg = FreebsdPkg::with_executable(fake.path());
    let name = PackageName::new("curl").unwrap();

    assert!(matches!(
        pkg.search("", &QueryOptions::default()),
        Err(FreebsdPkgError::InvalidQuery)
    ));
    for bad in [
        "   ", "-flag", "/switch", " curl", "curl ", "curl;rm", "a(b)",
    ] {
        assert!(
            matches!(
                pkg.search(bad, &QueryOptions::default()),
                Err(FreebsdPkgError::InvalidQuery)
            ),
            "accepted search query {bad:?}"
        );
        assert!(
            matches!(
                pkg.list(bad, &QueryOptions::default()),
                Err(FreebsdPkgError::InvalidQuery)
            ),
            "accepted list query {bad:?}"
        );
    }
    for bad_flag in [
        "   ",
        " flag",
        "flag",
        "/flag",
        "-",
        "--",
        "--bad&flag",
        "--bad(flag)",
        "--bad;flag",
    ] {
        assert!(
            matches!(
                pkg.list("", &QueryOptions::new().with_flag(bad_flag)),
                Err(FreebsdPkgError::InvalidQuery)
            ),
            "accepted list flag {bad_flag:?}"
        );
        assert!(
            matches!(
                pkg.install_with_options(&name, &ActionOptions::new().with_flag(bad_flag)),
                Err(FreebsdPkgError::InvalidQuery)
            ),
            "accepted install flag {bad_flag:?}"
        );
    }
    assert!(matches!(
        pkg.install_with_options(&name, &ActionOptions::new().with_version("1.0")),
        Err(FreebsdPkgError::UnsupportedOption(_))
    ));
    let extra = QueryOptions::new().with_extra("unknown", Box::new(true));
    assert!(matches!(
        pkg.list("", &extra),
        Err(FreebsdPkgError::UnsupportedOption(key)) if key == "unknown"
    ));
    assert!(matches!(
        pkg.search("curl", &extra),
        Err(FreebsdPkgError::UnsupportedOption(key)) if key == "unknown"
    ));
    let action_extra = ActionOptions::new().with_extra("unknown", Box::new(true));
    assert!(matches!(
        pkg.install_with_options(&name, &action_extra),
        Err(FreebsdPkgError::UnsupportedOption(key)) if key == "unknown"
    ));

    match retry(|| pkg.install(&name)) {
        Err(FreebsdPkgError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@pkg.freebsd.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}

#[test]
fn freebsd_pkg_timeout_bounds_execution() {
    let fake = FakeBin::new("", "", 0);
    let staged = fake.dir.join("pkg-timeout.staged");
    fs::write(&staged, "#!/bin/sh\nsleep 2\n").unwrap();
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&staged, fake.path()).unwrap();
    let pkg = FreebsdPkg::with_executable(fake.path()).with_timeout(Duration::from_millis(150));
    let name = PackageName::new("ripgrep").unwrap();
    match pkg.install(&name) {
        Err(FreebsdPkgError::Io(error)) => {
            assert!(
                error.to_string().contains("timed out"),
                "unexpected error: {error}"
            );
        }
        other => panic!("expected timeout Io error, got {other:?}"),
    }
}
