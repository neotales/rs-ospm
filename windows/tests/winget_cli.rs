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
        Self::with_exit_output(stdout, "", 0)
    }

    fn with_exit(stdout: &str, code: i32) -> Self {
        Self::with_exit_output(stdout, "", code)
    }

    fn with_exit_output(stdout: &str, stderr: &str, code: i32) -> Self {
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
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("winget.stdout"), stdout).unwrap();
        fs::write(dir.join("winget.stderr"), stderr).unwrap();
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
    let fake = FakeBin::new(
        "Name                    Version\n\
         ----------------------------------------------------\n\
         BurntSushi.ripgrep.MSVC 14.1.0\n",
    );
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
    assert_eq!(
        fake.args(),
        vec![
            "upgrade",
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

    retry(|| winget.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "uninstall",
            "--exact",
            "--id",
            "BurntSushi.ripgrep.MSVC",
            "--disable-interactivity",
            "--scope",
            "user"
        ]
    );

    retry(|| winget.update_sources()).unwrap();
    assert_eq!(fake.args(), vec!["source", "update"]);

    assert!(retry(|| winget.is_installed(&pkg)).unwrap());
    assert_eq!(
        fake.args(),
        vec![
            "list",
            "--exact",
            "--id",
            "BurntSushi.ripgrep.MSVC",
            "--accept-source-agreements",
            "--scope",
            "user"
        ]
    );
    let hits = retry(|| winget.search("ripgrep", &QueryOptions::default())).unwrap();
    assert_eq!(
        fake.args(),
        vec!["search", "--accept-source-agreements", "--", "ripgrep"]
    );
    assert_eq!(hits.len(), 1);
    let listed = retry(|| winget.list("", &QueryOptions::default())).unwrap();
    assert_eq!(
        fake.args(),
        vec!["list", "--accept-source-agreements", "--scope", "user"]
    );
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

#[test]
fn localized_and_compact_tables_parse_without_english_headers() {
    let fake = FakeBin::new(
        "Nom        Identifiant    Version\n\
         ------------------------------------------\n\
         Foo Tool   Vendor.Foo     1.2.3\n\
         No package found for missing\n",
    );
    let winget = Winget::with_executable(fake.path());
    let listed = retry(|| winget.list("", &QueryOptions::default())).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Vendor.Foo");
    assert_eq!(listed[0].version, "1.2.3");
    assert_eq!(listed[0].metadata["display_name"], "Foo Tool");
}

#[cfg(unix)]
#[test]
fn win_get_no_match_hresult_returns_empty_results_and_false() {
    // POSIX exit status truncates 0x8A150014 to its low byte (20).
    let fake = FakeBin::with_exit("", 20);
    let winget = Winget::with_executable(fake.path());
    let pkg = PackageName::new("missing.tool").unwrap();

    assert!(
        retry(|| winget.list("", &QueryOptions::default()))
            .unwrap()
            .is_empty()
    );
    assert!(
        retry(|| winget.search("missing", &QueryOptions::default()))
            .unwrap()
            .is_empty()
    );
    assert!(!retry(|| winget.is_installed(&pkg)).unwrap());
}

#[test]
fn winget_rejects_switches_untrimmed_flags_and_metacharacters_and_redacts_stderr() {
    let fake = FakeBin::new("");
    let winget = Winget::with_executable(fake.path());
    let pkg = PackageName::new("ripgrep").unwrap();
    for flag in [
        "   ",
        " --scope",
        "/user",
        "scope",
        "--bad(flag)",
        "--bad;flag",
        "-",
        "--",
    ] {
        assert!(
            matches!(
                winget.install_with_options(
                    &pkg,
                    &neotales_ospm_core::ActionOptions::new().with_flag(flag)
                ),
                Err(WingetError::InvalidQuery)
            ),
            "accepted flag {flag:?}"
        );
    }
    for query in [
        "   ", " ripgrep", "ripgrep ", "/scope", "-scope", "a(b)", "a';b",
    ] {
        assert!(
            matches!(
                winget.search(query, &QueryOptions::default()),
                Err(WingetError::InvalidQuery)
            ),
            "accepted query {query:?}"
        );
    }

    let failing = FakeBin::with_exit_output(
        "",
        "download failed from https://user:secret@example.org/file\n",
        1,
    );
    let failing_winget = Winget::with_executable(failing.path());
    match retry(|| failing_winget.list("", &QueryOptions::default())) {
        Err(WingetError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@example.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}

#[test]
fn parses_lf_crlf_and_progress_overwritten_localized_tables() {
    let fixtures = [
        (
            "lf",
            "Nom        Identifiant    Version\n\
             -------------------------------------------\n\
             Foo Tool   Vendor.Foo     1.2.3\n",
        ),
        (
            "crlf",
            "Nom        Identifiant    Version\r\n\
             -------------------------------------------\r\n\
             Foo Tool   Vendor.Foo     1.2.3\r\n",
        ),
        (
            "progress-prefixed",
            "Recherche...\rNom        Identifiant    Version\r\n\
             -------------------------------------------\r\n\
             Chargement...\rFoo Tool   Vendor.Foo     1.2.3\r\n",
        ),
    ];
    for (label, stdout) in fixtures {
        let fake = FakeBin::new(stdout);
        let winget = Winget::with_executable(fake.path());
        let listed = retry(|| winget.list("", &QueryOptions::default())).unwrap();
        assert_eq!(listed.len(), 1, "fixture {label}: {listed:?}");
        assert_eq!(listed[0].name, "Vendor.Foo", "fixture {label}");
        assert_eq!(listed[0].version, "1.2.3", "fixture {label}");
        assert_eq!(
            listed[0].metadata["display_name"], "Foo Tool",
            "fixture {label}"
        );
    }
}
