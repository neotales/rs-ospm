//! Feature-gated MIT umbrella crate for archive, release, and installer runners.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "aqua")]
pub use neotales_ospm_aqua as aqua;
#[cfg(feature = "archive")]
pub use neotales_ospm_archive as archive;
#[cfg(feature = "github")]
pub use neotales_ospm_github as github;
#[cfg(feature = "gitlab")]
pub use neotales_ospm_gitlab as gitlab;
#[cfg(feature = "release")]
pub use neotales_ospm_release as release;
#[cfg(feature = "win-installer")]
pub use neotales_ospm_win_installer as win_installer;
