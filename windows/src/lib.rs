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

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "installers-local",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
