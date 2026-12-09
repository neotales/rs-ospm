//! Client safety and error-handling tests for `neotales-ospm-rpm`.

#![cfg(feature = "rpm-native")]
use neotales_ospm_linux::rpm::{Error, Rpm};

#[test]
fn rpm_client_rejects_nul_path_and_missing_shim() {
    // SAFETY: Testing error handling without loading any real library.
    let nul_res = unsafe { Rpm::load("/tmp/nonexistent-shim.so", "bad\0path") };
    assert!(matches!(nul_res, Err(Error::InvalidInput)));

    // SAFETY: Testing error handling without loading any real library.
    let rel_res = unsafe { Rpm::load("relative-rpm-shim.so", "/usr/lib64/librpm.so.10") };
    assert!(matches!(rel_res, Err(Error::InvalidInput)));

    // SAFETY: Nonexistent path cannot execute code.
    let load_res = unsafe {
        Rpm::load(
            "/tmp/nonexistent-rpm-shim-vaelget.so",
            "/usr/lib64/librpm.so.10",
        )
    };
    assert!(matches!(load_res, Err(Error::Load(_))));
}
