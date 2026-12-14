//! Offline process integration tests for `neotales-ospm-freebsd-ports-cli`.
#![cfg(feature = "freebsd-ports")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_unix::freebsd_ports::{FreeBsdPorts, PortOrigin, PortsError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakePortsEnv {
    dir: PathBuf,
    make_exe: PathBuf,
    pkg_exe: PathBuf,
}

impl FakePortsEnv {
    fn new(make_stdout: &str, pkg_stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-ports-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let make_exe = dir.join("make");
        let pkg_exe = dir.join("pkg");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        for (exe, stdout) in [(&make_exe, make_stdout), (&pkg_exe, pkg_stdout)] {
            fs::write(exe, script).unwrap();
            fs::set_permissions(exe, fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(format!("{}.stdout", exe.display()), stdout).unwrap();
        }
        Self {
            dir,
            make_exe,
            pkg_exe,
        }
    }

    fn make_args(&self) -> Vec<String> {
        read_args(&self.make_exe)
    }

    fn pkg_args(&self) -> Vec<String> {
        read_args(&self.pkg_exe)
    }
}

fn read_args(exe: &Path) -> Vec<String> {
    fs::read_to_string(format!("{}.args", exe.display()))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

impl Drop for FakePortsEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn retry<T>(mut f: impl FnMut() -> Result<T, PortsError>) -> Result<T, PortsError> {
    for attempt in 0..20 {
        match f() {
            Err(PortsError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn port_origin_validation_and_operations() {
    assert!(PortOrigin::new("textproc/ripgrep").is_ok());
    assert!(PortOrigin::new("ripgrep").is_err());
    assert!(PortOrigin::new("../etc/passwd").is_err());
    assert!(PortOrigin::new("a/b/c").is_err());
    assert!(PortOrigin::new("-flag/port").is_err());

    let fake = FakePortsEnv::new(
        "Port:\tripgrep-14.1.0\nPath:\t/usr/ports/textproc/ripgrep\nInfo:\tSearch tool\n\n",
        "ripgrep-14.1.0                 textproc/ripgrep\n",
    );
    let ports = FreeBsdPorts::new()
        .with_ports_dir("/custom/ports")
        .with_executables(&fake.make_exe, &fake.pkg_exe)
        .with_batch(true);
    let origin = PortOrigin::new("textproc/ripgrep").unwrap();

    retry(|| ports.install(&origin)).unwrap();
    assert_eq!(
        fake.make_args(),
        vec![
            "-C",
            "/custom/ports/textproc/ripgrep",
            "BATCH=yes",
            "install",
            "clean"
        ]
    );

    retry(|| ports.deinstall(&origin)).unwrap();
    assert_eq!(
        fake.make_args(),
        vec!["-C", "/custom/ports/textproc/ripgrep", "deinstall"]
    );

    let installed = retry(|| ports.list_installed()).unwrap();
    assert_eq!(fake.pkg_args(), vec!["info", "-ao"]);
    assert_eq!(installed[0].name, "ripgrep");
    assert_eq!(installed[0].version, "14.1.0");
    assert_eq!(installed[0].metadata["origin"], "textproc/ripgrep");
    assert!(retry(|| ports.is_installed(&origin)).unwrap());

    let found = retry(|| ports.search("ripgrep")).unwrap();
    assert_eq!(
        fake.make_args(),
        vec!["-C", "/custom/ports", "--", "quicksearch", "key=ripgrep"]
    );
    assert_eq!(found[0].name, "ripgrep");
    assert_eq!(found[0].metadata["description"], "Search tool");

    assert!(matches!(
        ports.search("bad;rm"),
        Err(PortsError::InvalidQuery)
    ));
}
