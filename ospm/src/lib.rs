//! Unified MIT facade crate over consolidated `rs-ospm` backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "archives")]
pub use neotales_ospm_archives as archives;
#[cfg(feature = "lang-tools")]
pub use neotales_ospm_lang_tools as lang_tools;
#[cfg(feature = "linux")]
pub use neotales_ospm_linux as linux;
#[cfg(feature = "unix")]
pub use neotales_ospm_unix as unix;
#[cfg(feature = "windows")]
pub use neotales_ospm_windows as windows;
