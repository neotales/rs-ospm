//! Read-only integration tests for an explicitly configured libalpm installation.
#![cfg(feature = "pacman")]
use neotales_ospm_core::{List, QueryOptions};
#[cfg(unix)]
use neotales_ospm_linux_shims::pacman::Error;
use neotales_ospm_linux_shims::pacman::Pacman;

#[test]
fn installed_packages_when_configured() {
    let Some(path) = std::env::var_os("NEOTALES_OSPM_LIBALPM") else {
        return;
    };
    // SAFETY: The test environment supplies a trusted libalpm 16 library.
    let pacman = unsafe { Pacman::load(path, "/", "/var/lib/pacman/") }.unwrap();
    let packages = pacman.list("pacman", &QueryOptions::default()).unwrap();
    assert!(
        packages
            .iter()
            .any(|p| p.name == "pacman" && !p.version.is_empty())
    );
}

#[cfg(unix)]
mod fixture {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    const SOURCE: &str = r#"
#include <stddef.h>
const char *alpm_version(void) { return "16.0.0"; }
void *alpm_initialize(const char *root, const char *dbpath, int *erc) {
    (void)root; (void)dbpath;
    static int handle;
    if (erc) *erc = 0;
    return &handle;
}
int alpm_release(void *handle) { (void)handle; return 0; }
void *alpm_get_localdb(void *handle) { (void)handle; static int db; return &db; }
void *alpm_db_get_pkgcache(void *db) { (void)db; return NULL; }
int alpm_errno(void *handle) { (void)handle; return STUB_ERRNO; }
const char *alpm_pkg_get_name(void *pkg) { (void)pkg; return NULL; }
const char *alpm_pkg_get_version(void *pkg) { (void)pkg; return NULL; }
const char *alpm_pkg_get_arch(void *pkg) { (void)pkg; return NULL; }
const char *alpm_pkg_get_desc(void *pkg) { (void)pkg; return NULL; }
"#;

    pub struct Fixture {
        pub dir: PathBuf,
        pub library: PathBuf,
    }

    impl Fixture {
        pub fn build(errno: i32) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ospm-pacman-shim-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            let source = dir.join("libalpm_stub.c");
            let library = dir.join("libalpm_stub.so");
            fs::write(&source, SOURCE).unwrap();
            assert!(
                Command::new("cc")
                    .args(["-shared", "-fPIC", &format!("-DSTUB_ERRNO={errno}"), "-o"])
                    .arg(&library)
                    .arg(&source)
                    .status()
                    .unwrap()
                    .success()
            );
            fs::remove_file(source).unwrap();
            Self { dir, library }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(unix)]
#[test]
fn pacman_shim_reports_cache_error_instead_of_empty_database() {
    let fixture = fixture::Fixture::build(5);
    // SAFETY: Fixture implements the documented libalpm 16 ABI for testing.
    let pacman = unsafe { Pacman::load(&fixture.library, "/", "/var/lib/pacman/") }.unwrap();
    let result = pacman.list("", &QueryOptions::default());
    assert!(matches!(result, Err(Error::Database)));
}

#[cfg(unix)]
#[test]
fn pacman_shim_accepts_empty_cache_when_errno_is_zero() {
    let fixture = fixture::Fixture::build(0);
    // SAFETY: Fixture implements the documented libalpm 16 ABI for testing.
    let pacman = unsafe { Pacman::load(&fixture.library, "/", "/var/lib/pacman/") }.unwrap();
    let packages = pacman.list("", &QueryOptions::default()).unwrap();
    assert!(packages.is_empty());
}
