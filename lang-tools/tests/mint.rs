//! Offline process integration tests for `neotales-ospm-mint-cli`.
#![cfg(feature = "mint")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::PackageName;
use neotales_ospm_lang_tools::mint::{Mint, MintError, MintPackage};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-mint-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("mint");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("mint.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, MintError>) -> Result<T, MintError> {
    for attempt in 0..20 {
        match f() {
            Err(MintError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn mint_package_validation_and_operations() {
    assert!(MintPackage::new("realm/SwiftLint@0.57.0").is_ok());
    assert!(MintPackage::new("../bad/repo").is_err());
    assert!(MintPackage::new("flat-name").is_err());

    let fake = FakeBin::new("Installed packages:\nrealm/SwiftLint\n  - 0.57.0 *\n");
    let mint = Mint::with_executable(fake.path());
    let pkg = MintPackage::new("realm/SwiftLint@0.57.0").unwrap();

    retry(|| mint.install(&pkg)).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "realm/SwiftLint@0.57.0"]);

    retry(|| mint.uninstall(&PackageName::new("SwiftLint").unwrap())).unwrap();
    assert_eq!(fake.args(), vec!["uninstall", "--", "SwiftLint"]);

    let listed = retry(|| mint.list()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "realm/SwiftLint");
    assert_eq!(listed[0].version, "0.57.0");
    assert!(retry(|| mint.is_installed("SwiftLint")).unwrap());

    let multi_fake = FakeBin::new(
        "Installed packages:\nrealm/SwiftLint\n - 0.56.0\n - 0.57.0 *\nowner/tool@1.2.3\n",
    );
    let multi_mint = Mint::with_executable(multi_fake.path());
    let multi = retry(|| multi_mint.list()).unwrap();
    assert_eq!(multi.len(), 2);
    assert_eq!(multi[0].version, "0.57.0");
    assert_eq!(multi[1].name, "owner/tool");
    assert_eq!(multi[1].version, "1.2.3");
}
