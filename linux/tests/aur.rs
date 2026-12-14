//! Offline loopback RPC and process integration tests for `neotales-ospm-aur`.
#![cfg(feature = "aur")]
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{IsInstalled, List, PackageName, QueryOptions, Remove, Search};
use neotales_ospm_linux::aur::{Aur, AurError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakePacman {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakePacman {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-aur-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pacman");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("pacman.stdout"), stdout).unwrap();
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

impl Drop for FakePacman {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn retry<T>(mut f: impl FnMut() -> Result<T, AurError>) -> Result<T, AurError> {
    for attempt in 0..20 {
        match f() {
            Err(AurError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

fn spawn_mock_rpc(body: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 1024];
            let _ = stream.read(&mut req);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn aur_search_info_foreign_list_and_remove() {
    let fake = FakePacman::new("yay-bin 12.4.2-1\nparu-bin 2.0.4-1\n");
    let aur = Aur::new().with_pacman(fake.path()).with_assume_yes(true);

    let foreign = retry(|| aur.list("", &QueryOptions::default())).unwrap();
    assert_eq!(foreign.len(), 2);
    assert_eq!(fake.args(), vec!["-Qm"]);

    assert!(retry(|| aur.is_installed(&PackageName::new("yay-bin").unwrap())).unwrap());

    retry(|| aur.remove(&PackageName::new("yay-bin").unwrap())).unwrap();
    assert_eq!(fake.args(), vec!["-R", "--noconfirm", "--", "yay-bin"]);

    assert!(matches!(
        Aur::new().with_rpc_base_url("http://aur.example.org"),
        Err(AurError::InvalidBaseUrl)
    ));

    let (base_url, handle) = spawn_mock_rpc(
        r#"{"type":"search","results":[{"Name":"yay-bin","Version":"12.4.2-1","Description":"AUR helper","PackageBase":"yay-bin"}]}"#,
    );
    let rpc_aur = Aur::new().with_rpc_base_url(base_url).unwrap();
    let hits = rpc_aur.search("yay", &QueryOptions::default()).unwrap();
    handle.join().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "yay-bin");
    assert_eq!(hits[0].metadata["description"], "AUR helper");

    let (info_url, info_handle) = spawn_mock_rpc(
        r#"{"type":"multiinfo","results":[{"Name":"yay-bin","Version":"12.4.2-1","Maintainer":"jguer","PackageBase":"yay-bin"}]}"#,
    );
    let info_aur = Aur::new().with_rpc_base_url(info_url).unwrap();
    let info = info_aur
        .info(&PackageName::new("yay-bin").unwrap())
        .unwrap()
        .unwrap();
    info_handle.join().unwrap();
    assert_eq!(info.maintainer.as_deref(), Some("jguer"));
}

#[test]
fn aur_rejects_ssrf_and_credential_urls_and_handles_empty_foreign_exit_1() {
    for bad in [
        "https://user:pass@aur.archlinux.org",
        "https://169.254.169.254",
        "https://10.0.0.1",
        "https://127.0.0.1",
        "https://localhost",
        "https://localhost.",
        "https://sub.localhost.",
        "https://[::1]",
        "http://192.168.1.1",
    ] {
        assert!(matches!(
            Aur::new().with_rpc_base_url(bad),
            Err(AurError::InvalidBaseUrl)
        ));
    }

    let fake_empty = FakePacman::new("");
    fs::write(fake_empty.path(), "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(fake_empty.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let aur_empty = Aur::new().with_pacman(fake_empty.path());
    assert!(
        retry(|| aur_empty.list("", &QueryOptions::default()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn aur_failures_redact_stderr_credentials() {
    let fake = FakePacman::new("");
    fs::write(
        fake.path(),
        "#!/bin/sh\necho 'failed https://user:secret@aur.archlinux.org/rpc' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(fake.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let aur = Aur::new().with_pacman(fake.path());

    match retry(|| aur.list("", &QueryOptions::default())) {
        Err(AurError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@aur.archlinux.org"));
        }
        other => panic!("expected list CommandFailed, got {other:?}"),
    }

    let pkg = PackageName::new("yay-bin").unwrap();
    match retry(|| aur.remove(&pkg)) {
        Err(AurError::CommandFailed { stderr, .. }) => {
            let text = String::from_utf8_lossy(&stderr);
            assert!(!text.contains("secret"));
            assert!(text.contains("[REDACTED]@aur.archlinux.org"));
        }
        other => panic!("expected remove CommandFailed, got {other:?}"),
    }
}
