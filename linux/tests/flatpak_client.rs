//! Client safety and error-handling tests for `neotales-ospm-flatpak`.

#![cfg(feature = "flatpak-native")]
use neotales_ospm_linux::flatpak::{Error, Flatpak, FlatpakScope};

#[test]
fn flatpak_client_rejects_nul_path_and_missing_shim() {
    // SAFETY: Testing input validation without loading any library.
    let nul_res = unsafe {
        Flatpak::load(
            "/tmp/nonexistent-flatpak-shim.so",
            "bad\0path",
            FlatpakScope::System,
        )
    };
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
            "/tmp/nonexistent-flatpak-shim-vaelget.so",
            "/usr/lib64/libflatpak.so.0",
            FlatpakScope::User,
        )
    };
    assert!(matches!(load_res, Err(Error::Load(_))));
}
