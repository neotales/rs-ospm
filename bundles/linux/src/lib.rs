//! Feature-gated MIT umbrella crate for Linux package manager OSPM backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "apt")]
pub use neotales_ospm_apt as apt;
#[cfg(feature = "apt-cli")]
pub use neotales_ospm_apt_cli as apt_cli;
#[cfg(feature = "aur")]
pub use neotales_ospm_aur as aur;
#[cfg(feature = "dnf-cli")]
pub use neotales_ospm_dnf_cli as dnf_cli;
#[cfg(feature = "flatpak")]
pub use neotales_ospm_flatpak as flatpak;
#[cfg(feature = "flatpak-cli")]
pub use neotales_ospm_flatpak_cli as flatpak_cli;
#[cfg(feature = "pacman")]
pub use neotales_ospm_pacman as pacman;
#[cfg(feature = "pacman-cli")]
pub use neotales_ospm_pacman_cli as pacman_cli;
#[cfg(feature = "rpm")]
pub use neotales_ospm_rpm as rpm;
#[cfg(feature = "yum-cli")]
pub use neotales_ospm_yum_cli as yum_cli;
