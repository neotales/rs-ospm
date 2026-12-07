//! Feature-gated MIT macOS and BSD package management CLI backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "brew")]
pub mod brew;
#[cfg(feature = "freebsd-ports")]
pub mod freebsd_ports;
#[cfg(feature = "macports-cli")]
pub mod macports_cli;

#[allow(dead_code)]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
