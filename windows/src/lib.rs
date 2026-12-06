//! Feature-gated MIT Windows package management, COM API, and installer runners.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

#[cfg(feature = "chocolatey-cli")]
#[forbid(unsafe_code)]
pub mod chocolatey_cli;
#[cfg(feature = "scoop-cli")]
#[forbid(unsafe_code)]
pub mod scoop_cli;
#[cfg(feature = "installers-local")]
#[forbid(unsafe_code)]
pub mod win_installer;
#[cfg(feature = "winget-native")]
pub mod winget;
#[cfg(feature = "winget-cli")]
#[forbid(unsafe_code)]
pub mod winget_cli;
