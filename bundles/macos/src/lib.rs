//! Feature-gated MIT umbrella crate for macOS package manager backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "macports-cli")]
pub use neotales_ospm_macports_cli as macports_cli;
#[cfg(feature = "mint-cli")]
pub use neotales_ospm_mint_cli as mint_cli;
