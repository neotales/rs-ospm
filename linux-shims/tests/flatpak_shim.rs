//! ABI contract tests for `neotales-ospm-flatpak-shim`.

#![cfg(feature = "flatpak")]
use std::ptr::{null, null_mut};

use neotales_ospm_linux_shims::flatpak::{
    Flatpak, FlatpakScope, neotales_ospm_flatpak_abi_version, neotales_ospm_flatpak_list,
};

#[test]
fn flatpak_shim_abi_version_and_null_guards() {
    assert_eq!(neotales_ospm_flatpak_abi_version(), 1);
    // SAFETY: Testing explicit null guards in C ABI entrypoint.
    let rc = unsafe { neotales_ospm_flatpak_list(null(), 0, None, null_mut()) };
    assert_eq!(rc, -1);

    // SAFETY: Nonexistent library cannot be loaded.
    let err_load = unsafe { Flatpak::load("/nonexistent/libflatpak.so.0", FlatpakScope::User) };
    assert!(err_load.is_err());
}
