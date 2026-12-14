//! ABI contract tests for `neotales-ospm-rpm-shim`.

#![cfg(feature = "rpm")]
use std::ptr::{null, null_mut};

#[cfg(unix)]
use neotales_ospm_core::{List, QueryOptions};
#[cfg(unix)]
use neotales_ospm_linux_shims::rpm::Error;
use neotales_ospm_linux_shims::rpm::{Rpm, neotales_ospm_rpm_abi_version, neotales_ospm_rpm_list};

#[test]
fn rpm_shim_abi_version_and_null_guards() {
    assert_eq!(neotales_ospm_rpm_abi_version(), 1);
    // SAFETY: Testing explicit null guards in C ABI entrypoint.
    let rc = unsafe { neotales_ospm_rpm_list(null(), None, null_mut()) };
    assert_eq!(rc, -1);

    let missing = std::ffi::CString::new("/nonexistent/librpm.so.10").unwrap();
    // SAFETY: Passing valid NUL-terminated path to nonexistent library.
    let err_load = unsafe { Rpm::load("/nonexistent/librpm.so.10") };
    assert!(err_load.is_err());
    let _ = missing;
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
int rpmReadConfigFiles(const char *a, const char *b) { (void)a; (void)b; return 0; }
void *rpmtsCreate(void) { static int ts; return &ts; }
void *rpmtsFree(void *ts) { return ts; }
void *rpmtsInitIterator(const void *ts, unsigned int tag, const void *key, size_t keylen) {
    (void)ts; (void)tag; (void)key; (void)keylen;
#ifdef FAIL_INIT
    return NULL;
#else
    static int iter;
    return &iter;
#endif
}
void *rpmdbNextIterator(void *iter) { (void)iter; return NULL; }
void *rpmdbFreeIterator(void *iter) { return iter; }
const char *headerGetString(void *hdr, unsigned int tag) { (void)hdr; (void)tag; return NULL; }
"#;

    pub struct Fixture {
        pub dir: PathBuf,
        pub library: PathBuf,
    }

    impl Fixture {
        pub fn build(fail_init: bool) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ospm-rpm-shim-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            let source = dir.join("librpm_stub.c");
            let library = dir.join("librpm_stub.so");
            fs::write(&source, SOURCE).unwrap();
            let mut command = Command::new("cc");
            command.args(["-shared", "-fPIC", "-o"]);
            command.arg(&library).arg(&source);
            if fail_init {
                command.arg("-DFAIL_INIT");
            }
            assert!(command.status().unwrap().success());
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
fn rpm_shim_reports_iterator_init_failure_instead_of_empty_database() {
    let fixture = fixture::Fixture::build(true);
    // SAFETY: Fixture implements the documented librpm ABI for testing.
    let rpm = unsafe { Rpm::load(&fixture.library) }.unwrap();
    let result = rpm.list("", &QueryOptions::default());
    assert!(matches!(result, Err(Error::Database)));
}

#[cfg(unix)]
#[test]
fn rpm_shim_accepts_legitimate_empty_database() {
    let fixture = fixture::Fixture::build(false);
    // SAFETY: Fixture implements the documented librpm ABI for testing.
    let rpm = unsafe { Rpm::load(&fixture.library) }.unwrap();
    let packages = rpm.list("", &QueryOptions::default()).unwrap();
    assert!(packages.is_empty());
}
