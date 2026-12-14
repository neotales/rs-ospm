//! Offline process integration tests for `neotales-ospm-mix-escript`.
#![cfg(feature = "mix")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{Install, IsInstalled, List, PackageName, QueryOptions, Remove};
use neotales_ospm_lang_tools::mix::{MixError, MixEscript};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-mix-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("mix");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("mix.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, MixError>) -> Result<T, MixError> {
    for attempt in 0..20 {
        match f() {
            Err(MixError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn mix_escript_operations_and_listing() {
    let fake = FakeBin::new("* earmark\n* hex\n");
    let mix = MixEscript::with_executable(fake.path()).with_force(true);
    let pkg = PackageName::new("earmark").unwrap();

    retry(|| mix.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["escript.install", "hex", "--force", "--", "earmark"]
    );

    retry(|| mix.install_version(&pkg, "1.4.46")).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "escript.install",
            "hex",
            "--force",
            "--",
            "earmark",
            "1.4.46"
        ]
    );

    let listed = retry(|| mix.list("", &QueryOptions::default())).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(retry(|| mix.is_installed(&pkg)).unwrap());
    assert!(matches!(
        mix.list("", &QueryOptions::new().with_version("1.4.46")),
        Err(MixError::UnsupportedOption(key)) if key == "version"
    ));

    retry(|| mix.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["escript.uninstall", "--force", "--", "earmark"]
    );
}
