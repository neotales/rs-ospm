//! Offline process integration tests for `neotales-ospm-rv-tool`.
#![cfg(feature = "rv")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{Install, IsInstalled, List, PackageName, QueryOptions, Remove};
use neotales_ospm_lang_tools::rv::{RvError, RvTool};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-rv-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("rv");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("rv.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, RvError>) -> Result<T, RvError> {
    for attempt in 0..20 {
        match f() {
            Err(RvError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn rv_tool_operations_and_parsing() {
    let fake = FakeBin::new("rubocop@1.70.0\nrerun v0.14.0\n");
    let rv = RvTool::with_executable(fake.path());
    let pkg = PackageName::new("rubocop").unwrap();

    retry(|| rv.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["tool", "install", "--", "rubocop"]);

    retry(|| rv.install_version(&pkg, "1.70.0")).unwrap();
    assert_eq!(fake.args(), vec!["tool", "install", "--", "rubocop@1.70.0"]);

    retry(|| rv.remove(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["tool", "uninstall", "--", "rubocop"]);

    let listed = retry(|| rv.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["tool", "list", "--format", "json"]);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].version, "1.70.0");
    assert_eq!(listed[1].version, "0.14.0");
    assert!(retry(|| rv.is_installed(&pkg)).unwrap());

    let json_fake = FakeBin::new(r#"[{"gem_name":"kramdown","version":"2.6.1"}]"#);
    let json_rv = RvTool::with_executable(json_fake.path());
    let json_listed = retry(|| json_rv.list("", &QueryOptions::default())).unwrap();
    assert_eq!(json_listed.len(), 1);
    assert_eq!(json_listed[0].name, "kramdown");
    assert_eq!(json_listed[0].version, "2.6.1");

    let table_fake = FakeBin::new(
        "┌──────────┬─────────┐\n│ gem_name │ version │\n├──────────┼─────────┤\n│ kramdown │ 2.6.1   │\n└──────────┴─────────┘\n",
    );
    let table_rv = RvTool::with_executable(table_fake.path());
    let table_listed = retry(|| table_rv.list("", &QueryOptions::default())).unwrap();
    assert_eq!(table_listed.len(), 1);
    assert_eq!(table_listed[0].name, "kramdown");
    assert_eq!(table_listed[0].version, "2.6.1");
}
