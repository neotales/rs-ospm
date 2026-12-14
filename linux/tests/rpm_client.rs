//! Client safety and error-handling tests for `neotales-ospm-rpm`.

#![cfg(feature = "rpm-native")]
use neotales_ospm_linux::rpm::{Error, Rpm};

#[test]
fn rpm_client_rejects_nul_path_and_missing_shim() {
    let abs_missing = std::env::temp_dir().join("nonexistent-rpm-shim-vaelget.so");

    // SAFETY: Testing error handling without loading any real library.
    let nul_res = unsafe { Rpm::load(&abs_missing, "bad\0path") };
    assert!(matches!(nul_res, Err(Error::InvalidInput)));

    let abs_lib = if cfg!(windows) {
        r"C:\Windows\System32\librpm.so.10"
    } else {
        "/usr/lib64/librpm.so.10"
    };

    // SAFETY: Testing error handling without loading any real library.
    let rel_res = unsafe { Rpm::load("relative-rpm-shim.so", abs_lib) };
    assert!(matches!(rel_res, Err(Error::InvalidInput)));

    // SAFETY: Nonexistent path cannot execute code.
    let load_res = unsafe { Rpm::load(&abs_missing, abs_lib) };
    assert!(matches!(load_res, Err(Error::Load(_))));

    // A bare soname is allowed; an absolute native library path is allowed.
    for valid in ["librpm.so.10", "librpm.so", abs_lib] {
        // SAFETY: Nonexistent shim path cannot execute code.
        let res = unsafe { Rpm::load(&abs_missing, valid) };
        assert!(matches!(res, Err(Error::Load(_))), "{valid}: {res:?}");
    }

    for invalid in [
        "",
        ".",
        "..",
        "./evil.so",
        "../librpm.so.10",
        "sub/librpm.so.10",
        "sub\\librpm.so.10",
        "evil.so",
        "librpm.so.10;rm",
        "librpm.so.10 ",
        " lib.rpm.so",
    ] {
        // SAFETY: Validation rejects the path before any dlopen.
        let res = unsafe { Rpm::load(&abs_missing, invalid) };
        assert!(
            matches!(res, Err(Error::InvalidInput)),
            "{invalid:?}: {res:?}"
        );
    }
}
