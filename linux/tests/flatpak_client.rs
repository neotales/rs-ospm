//! Client safety and error-handling tests for `neotales-ospm-flatpak`.

#![cfg(feature = "flatpak-native")]
use neotales_ospm_linux::flatpak::{Error, Flatpak, FlatpakScope};

#[test]
fn flatpak_client_rejects_nul_path_and_missing_shim() {
    let abs_missing = std::env::temp_dir().join("nonexistent-flatpak-shim-vaelget.so");

    // SAFETY: Testing input validation without loading any library.
    let nul_res = unsafe { Flatpak::load(&abs_missing, "bad\0path", FlatpakScope::System) };
    assert!(matches!(nul_res, Err(Error::InvalidInput)));

    // SAFETY: Nonexistent path cannot execute code.
    let rel_res = unsafe {
        Flatpak::load(
            "relative-flatpak-shim.so",
            "/usr/lib64/libflatpak.so.0",
            FlatpakScope::User,
        )
    };
    assert!(matches!(rel_res, Err(Error::InvalidInput)));

    // SAFETY: Nonexistent path cannot execute code.
    let load_res = unsafe {
        Flatpak::load(
            &abs_missing,
            "/usr/lib64/libflatpak.so.0",
            FlatpakScope::User,
        )
    };
    assert!(matches!(load_res, Err(Error::Load(_))));

    for valid in [
        "libflatpak.so.0",
        "libflatpak.so",
        "/usr/lib64/libflatpak.so.0",
    ] {
        // SAFETY: Nonexistent shim path cannot execute code.
        let res = unsafe { Flatpak::load(&abs_missing, valid, FlatpakScope::User) };
        assert!(matches!(res, Err(Error::Load(_))), "{valid}: {res:?}");
    }

    for invalid in [
        "",
        ".",
        "..",
        "./evil.so",
        "../libflatpak.so.0",
        "sub/libflatpak.so.0",
        "sub\\libflatpak.so.0",
        "evil.so",
        "libflatpak.so.0;rm",
        "libflatpak.so.0 ",
        " lib.flatpak.so",
    ] {
        // SAFETY: Validation rejects the path before any dlopen.
        let res = unsafe { Flatpak::load(&abs_missing, invalid, FlatpakScope::User) };
        assert!(
            matches!(res, Err(Error::InvalidInput)),
            "{invalid:?}: {res:?}"
        );
    }
}
