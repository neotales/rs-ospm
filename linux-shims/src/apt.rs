//! C ABI over libapt-pkg. Requires the `native` feature and system APT headers.
//!
//! This shim is LGPL-2.1-or-later; libapt-pkg is GPL-2.0-or-later.

#[cfg(target_os = "linux")]
mod native {
    use std::ffi::{CStr, c_char};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Mutex;

    static APT_LOCK: Mutex<()> = Mutex::new(());

    /// Version of the C ABI.
    #[unsafe(no_mangle)]
    pub extern "C" fn neotales_ospm_apt_abi_version() -> u32 {
        1
    }

    /// Query package installation status.
    ///
    /// # Safety
    /// `name` must be a valid, NUL-terminated string for the call's duration.
    ///
    /// Calls made through this shim are serialized by a shim-local mutex, but
    /// that lock does not coordinate with other libapt-pkg users in the same
    /// process (another shim copy or statically linked libapt-pkg). Callers
    /// must still serialize all process-wide libapt-pkg access themselves.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn neotales_ospm_apt_is_installed(name: *const c_char) -> i32 {
        if name.is_null() {
            return -1;
        }
        // SAFETY: The caller promises a valid NUL-terminated string.
        let name = match unsafe { CStr::from_ptr(name) }.to_str() {
            Ok(name) if !name.is_empty() => name,
            _ => return -1,
        };
        let _guard = APT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        catch_unwind(AssertUnwindSafe(|| {
            let mut cache = apt_pkg_native::Cache::get_singleton();
            // Reload the lazy singleton so package mutations after process
            // startup are reflected instead of serving a stale snapshot.
            cache.reload();
            let (name, arch) = name
                .split_once(':')
                .map_or((name, None), |(n, a)| (n, Some(a)));
            if name.is_empty() || arch == Some("") {
                return -1;
            }
            let mut iter = match arch {
                Some(arch) => cache.find_by_name_arch(name, arch),
                None => cache.find_by_name(name),
            };
            i32::from(
                iter.next()
                    .is_some_and(|pkg| pkg.current_version().is_some()),
            )
        }))
        .unwrap_or(-1)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn validates_input_and_finds_an_installed_package() {
            // The installed-package probe depends on host package metadata.
            // Debian hosts carry base-files, while a Linux host with libapt-pkg
            // headers can have an empty dpkg status database.
            let has_base_files = std::fs::read_to_string("/var/lib/dpkg/status")
                .map(|status| status.lines().any(|line| line == "Package: base-files"))
                .unwrap_or(false);
            // SAFETY: Both pointers are null or valid static C strings.
            unsafe {
                assert_eq!(neotales_ospm_apt_is_installed(std::ptr::null()), -1);
                assert_eq!(neotales_ospm_apt_is_installed(c"".as_ptr()), -1);
                if has_base_files {
                    assert_eq!(neotales_ospm_apt_is_installed(c"base-files".as_ptr()), 1);
                }
                assert_eq!(
                    neotales_ospm_apt_is_installed(c"not-a-real-neotales-package".as_ptr()),
                    0
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use native::{neotales_ospm_apt_abi_version, neotales_ospm_apt_is_installed};
