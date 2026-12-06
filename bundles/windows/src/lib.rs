//! Feature-gated MIT umbrella crate for Windows package manager and installer backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "chocolatey-cli")]
pub use neotales_ospm_chocolatey_cli as chocolatey_cli;
#[cfg(feature = "scoop-cli")]
pub use neotales_ospm_scoop_cli as scoop_cli;
#[cfg(feature = "win-installer")]
pub use neotales_ospm_win_installer as win_installer;
#[cfg(feature = "winget")]
pub use neotales_ospm_winget as winget;
#[cfg(feature = "winget-cli")]
pub use neotales_ospm_winget_cli as winget_cli;
