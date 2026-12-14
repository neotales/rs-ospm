//! Offline process integration tests for `neotales-ospm-flatpak-cli`.
#![cfg(feature = "flatpak-cli")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_linux::flatpak_cli::{Flatpak, FlatpakError, FlatpakScope};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        Self::new_with(stdout, "", 0)
    }

    fn new_with(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-fp-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("flatpak");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("flatpak.stdout"), stdout).unwrap();
        fs::write(dir.join("flatpak.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, FlatpakError>) -> Result<T, FlatpakError> {
    for attempt in 0..20 {
        match f() {
            Err(FlatpakError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn flatpak_scope_validation_and_ops() {
    let fake = FakeBin::new("org.mozilla.firefox\t132.0\n");
    let fp = Flatpak::with_executable(fake.path())
        .with_scope(FlatpakScope::System)
        .with_noninteractive(true);

    let bad = PackageName::new("not-reverse-dns").unwrap();
    assert!(matches!(fp.install(&bad), Err(FlatpakError::InvalidAppId)));

    let good = PackageName::new("org.mozilla.firefox").unwrap();
    retry(|| fp.install(&good)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "install",
            "--system",
            "--noninteractive",
            "--",
            "org.mozilla.firefox"
        ]
    );

    retry(|| fp.update(&good)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "update",
            "--system",
            "--noninteractive",
            "--",
            "org.mozilla.firefox"
        ]
    );

    retry(|| fp.remove(&good)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "uninstall",
            "--system",
            "--noninteractive",
            "--",
            "org.mozilla.firefox"
        ]
    );

    retry(|| fp.update_sources()).unwrap();
    assert_eq!(
        fake.args(),
        vec!["update", "--system", "--appstream", "--noninteractive"]
    );

    assert!(retry(|| fp.is_installed(&good)).unwrap());
    assert_eq!(
        retry(|| fp.list("", &QueryOptions::default()))
            .unwrap()
            .len(),
        1
    );
    let hits = retry(|| fp.search("firefox", &QueryOptions::default())).unwrap();
    assert_eq!(hits[0].name, "org.mozilla.firefox");
}

#[test]
fn flatpak_search_preserves_appstream_matches_while_list_filters_ids() {
    let fake = FakeBin::new("org.gnome.Calculator\t46.0\norg.mozilla.firefox\t132.0\n");
    let fp = Flatpak::with_executable(fake.path());

    let listed = retry(|| fp.list("firefox", &QueryOptions::default())).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "org.mozilla.firefox");

    // Upstream AppStream search may return app IDs that do not contain the query
    // string because it matched a summary/description; keep those results.
    let hits = retry(|| fp.search("math", &QueryOptions::default())).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(
        fake.args(),
        vec!["search", "--columns=application,version", "--", "math"]
    );

    let versioned = retry(|| fp.search("math", &QueryOptions::new().with_version("46.0"))).unwrap();
    assert_eq!(versioned.len(), 1);
    assert_eq!(versioned[0].name, "org.gnome.Calculator");
    assert_eq!(versioned[0].version, "46.0");
}

#[test]
fn flatpak_command_failures_redact_stderr_credentials() {
    let fake = FakeBin::new_with(
        "",
        "fetching https://user:secret@dl.flathub.org/repo failed\n",
        1,
    );
    let fp = Flatpak::with_executable(fake.path());
    match retry(|| fp.update_sources()) {
        Err(FlatpakError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@dl.flathub.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }
}
