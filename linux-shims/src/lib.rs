//! Feature-gated LGPL-2.1-or-later C ABI shims for Linux native package managers.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

#[cfg(feature = "apt-native")]
pub mod apt;
#[cfg(feature = "flatpak")]
pub mod flatpak;
#[cfg(feature = "pacman")]
pub mod pacman;
#[cfg(feature = "rpm")]
pub mod rpm;

#[cfg(any(feature = "flatpak", feature = "pacman", feature = "rpm"))]
pub(crate) fn pin_library(
    path: &std::path::Path,
) -> Result<&'static libloading::Library, libloading::Error> {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    static LIBRARIES: OnceLock<Mutex<BTreeMap<PathBuf, &'static libloading::Library>>> =
        OnceLock::new();
    let map = LIBRARIES.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&lib) = guard.get(path) {
        return Ok(lib);
    }
    // SAFETY: Caller supplies a trusted native library; pinning avoids unloading
    // libraries like libflatpak/librpm that register static constructors/destructors.
    let lib = unsafe { libloading::Library::new(path) }?;
    let leaked: &'static libloading::Library = Box::leak(Box::new(lib));
    guard.insert(path.to_path_buf(), leaked);
    Ok(leaked)
}

#[cfg(all(feature = "apt-native", target_os = "linux"))]
pub use apt::{neotales_ospm_apt_abi_version, neotales_ospm_apt_is_installed};
#[cfg(feature = "flatpak")]
pub use flatpak::{neotales_ospm_flatpak_abi_version, neotales_ospm_flatpak_list};
#[cfg(feature = "pacman")]
pub use pacman::{neotales_ospm_pacman_abi_version, neotales_ospm_pacman_list};
#[cfg(feature = "rpm")]
pub use rpm::{neotales_ospm_rpm_abi_version, neotales_ospm_rpm_list};
