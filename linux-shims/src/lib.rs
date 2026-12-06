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

#[cfg(all(feature = "apt-native", target_os = "linux"))]
pub use apt::{neotales_ospm_apt_abi_version, neotales_ospm_apt_is_installed};
#[cfg(feature = "flatpak")]
pub use flatpak::{neotales_ospm_flatpak_abi_version, neotales_ospm_flatpak_list};
#[cfg(feature = "pacman")]
pub use pacman::{neotales_ospm_pacman_abi_version, neotales_ospm_pacman_list};
#[cfg(feature = "rpm")]
pub use rpm::{neotales_ospm_rpm_abi_version, neotales_ospm_rpm_list};
