//! Feature-gated MIT archive extraction, release selection, GitHub, GitLab, and Aqua recipes.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "aqua")]
pub mod aqua;
#[cfg(feature = "archive")]
pub mod archive;
#[cfg(feature = "github")]
pub mod github;
#[cfg(feature = "gitlab")]
pub mod gitlab;
#[cfg(feature = "release")]
pub mod release;
