//! Offline process integration tests for `neotales-ospm-lang-tools::pipx`.
#![cfg(feature = "pipx")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, PackageName, QueryOptions, Remove, Update,
};
use neotales_ospm_lang_tools::pipx::{Pipx, PipxError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-pipx-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pipx");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\ncat \"$0.stderr\" >&2\nexit {code}\n"
        );
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("pipx.stdout"), stdout).unwrap();
        fs::write(dir.join("pipx.stderr"), stderr).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, PipxError>) -> Result<T, PipxError> {
    for attempt in 0..20 {
        match f() {
            Err(PipxError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn pipx_install_upgrade_remove_json_list_and_pep503_check() {
    let json = r#"{
        "pipx_spec_version": "0.1",
        "venvs": {
            "my-tool": {
                "metadata": {
                    "main_package": {
                        "package": "my-tool",
                        "package_version": "1.2.3",
                        "apps": ["my-tool", "my-helper"]
                    }
                }
            }
        }
    }"#;
    let fake = FakeBin::new(json, "", 0);
    let pipx = Pipx::with_executable(fake.path());
    let pkg = PackageName::new("My_Tool").unwrap();

    retry(|| pipx.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "My_Tool"]);

    retry(|| pipx.install_version(&pkg, "1.2.3")).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "My_Tool==1.2.3"]);

    retry(|| pipx.update(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["upgrade", "--", "My_Tool"]);

    retry(|| pipx.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["uninstall", "--", "My_Tool"]);

    let listed = retry(|| pipx.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["list", "--json"]);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "my-tool");
    assert_eq!(listed[0].version, "1.2.3");
    assert_eq!(listed[0].metadata["commands"], "my-tool, my-helper");
    assert!(retry(|| pipx.is_installed(&pkg)).unwrap());

    let versioned = retry(|| pipx.list("", &QueryOptions::new().with_version("1.2.3"))).unwrap();
    assert_eq!(versioned.len(), 1);
    assert_eq!(versioned[0].name, "my-tool");
    assert!(
        retry(|| pipx.list("", &QueryOptions::new().with_version("9.9.9")))
            .unwrap()
            .is_empty()
    );
    let extra = QueryOptions::new().with_extra("unknown", Box::new(true));
    assert!(matches!(
        pipx.list("", &extra),
        Err(PipxError::UnsupportedOption(key)) if key == "unknown"
    ));
    let action_extra = ActionOptions::new().with_extra("unknown", Box::new(true));
    assert!(matches!(
        pipx.install_with_options(&pkg, &action_extra),
        Err(PipxError::UnsupportedOption(key)) if key == "unknown"
    ));
}

#[test]
fn pipx_rejects_unsafe_inputs_malformed_json_and_redacts_stderr() {
    let fake = FakeBin::new("", "error from https://user:secret@pypi.org/simple\n", 1);
    let pipx = Pipx::with_executable(fake.path());
    let pkg = PackageName::new("black").unwrap();

    for bad in ["-flag", "   ", " black", "black ", " -flag", "black;rm"] {
        assert!(
            matches!(
                pipx.list(bad, &QueryOptions::default()),
                Err(PipxError::InvalidQuery)
            ),
            "accepted query {bad:?}"
        );
    }
    assert!(matches!(
        pipx.install_with_options(&pkg, &ActionOptions::new().with_flag("   ")),
        Err(PipxError::Io(_))
    ));
    assert!(matches!(
        pipx.install_version(&pkg, "-1.0"),
        Err(PipxError::InvalidVersion)
    ));
    match retry(|| pipx.install(&pkg)) {
        Err(PipxError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@pypi.org"));
        }
        other => panic!("expected CommandFailed, got {other:?}"),
    }

    let bad_json = FakeBin::new("{not valid json", "", 0);
    let pipx_bad_json = Pipx::with_executable(bad_json.path());
    assert!(matches!(
        retry(|| pipx_bad_json.list("", &QueryOptions::default())),
        Err(PipxError::InvalidOutput)
    ));
}
