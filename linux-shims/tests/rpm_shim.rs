//! ABI contract tests for `neotales-ospm-rpm-shim`.

#![cfg(feature = "rpm")]
use std::ptr::{null, null_mut};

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
