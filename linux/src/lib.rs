//! Feature-gated MIT Linux package manager CLI backends and dynamic LGPL shim clients.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

#[cfg(feature = "apt-native")]
pub mod apt;
#[cfg(feature = "apt-cli")]
#[forbid(unsafe_code)]
pub mod apt_cli;
#[cfg(feature = "aur")]
#[forbid(unsafe_code)]
pub mod aur;
#[cfg(feature = "dnf-cli")]
#[forbid(unsafe_code)]
pub mod dnf_cli;
#[cfg(feature = "flatpak-native")]
pub mod flatpak;
#[cfg(feature = "flatpak-cli")]
#[forbid(unsafe_code)]
pub mod flatpak_cli;
#[cfg(feature = "pacman-native")]
pub mod pacman;
#[cfg(feature = "pacman-cli")]
#[forbid(unsafe_code)]
pub mod pacman_cli;
#[cfg(feature = "rpm-native")]
pub mod rpm;
#[cfg(feature = "yum-cli")]
#[forbid(unsafe_code)]
pub mod yum_cli;

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
