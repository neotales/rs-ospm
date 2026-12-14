//! End-to-end tests with an explicitly supplied native shim.
#![cfg(feature = "pacman-native")]
use neotales_ospm_core::{List, QueryOptions};
use neotales_ospm_linux::pacman::{Error, Pacman};

#[test]
fn list_installed_when_configured() {
    let (Some(shim), Some(alpm)) = (
        std::env::var_os("NEOTALES_OSPM_PACMAN_SHIM"),
        std::env::var_os("NEOTALES_OSPM_LIBALPM"),
    ) else {
        return;
    };
    // SAFETY: The test environment supplies trusted compatible libraries.
    let pacman =
        unsafe { Pacman::load(shim, alpm.to_str().unwrap(), "/", "/var/lib/pacman/") }.unwrap();
    let packages = pacman.list("pacman", &QueryOptions::default()).unwrap();
    assert!(
        packages
            .iter()
            .any(|p| p.name == "pacman" && !p.version.is_empty())
    );
}

#[test]
fn pacman_client_rejects_relative_or_unsafe_native_library_paths() {
    let abs_missing = std::env::temp_dir().join("nonexistent-pacman-shim-vaelget.so");

    // SAFETY: Nonexistent shim path cannot execute code.
    let nul_res = unsafe { Pacman::load(&abs_missing, "bad\0path", "/", "/var/lib/pacman/") };
    assert!(matches!(nul_res, Err(Error::InvalidInput)));

    // SAFETY: Relative shim path is rejected before loading.
    let rel_shim =
        unsafe { Pacman::load("relative-shim.so", "libalpm.so.16", "/", "/var/lib/pacman/") };
    assert!(matches!(rel_shim, Err(Error::InvalidInput)));

    let abs_lib = if cfg!(windows) {
        r"C:\Windows\System32\libalpm.so.16"
    } else {
        "/usr/lib/libalpm.so.16"
    };
    for valid in ["libalpm.so.16", "libalpm.so", abs_lib] {
        // SAFETY: Nonexistent shim path cannot execute code.
        let res = unsafe { Pacman::load(&abs_missing, valid, "/", "/var/lib/pacman/") };
        assert!(matches!(res, Err(Error::Load(_))), "{valid}: {res:?}");
    }

    for invalid in [
        "",
        ".",
        "..",
        "./evil.so",
        "../libalpm.so.16",
        "sub/libalpm.so.16",
        "sub\\libalpm.so.16",
        "evil.so",
        "libalpm.so.16;id",
        "libalpm.so.16 ",
        " lib.alpm.so",
    ] {
        // SAFETY: Validation rejects the path before any dlopen.
        let res = unsafe { Pacman::load(&abs_missing, invalid, "/", "/var/lib/pacman/") };
        assert!(
            matches!(res, Err(Error::InvalidInput)),
            "{invalid:?}: {res:?}"
        );
    }
}
