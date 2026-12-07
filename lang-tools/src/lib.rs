//! Feature-gated MIT programming-language tool CLI backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "bun")]
pub mod bun;
#[cfg(feature = "cabal")]
pub mod cabal;
#[cfg(feature = "cargo")]
pub mod cargo;
#[cfg(feature = "composer")]
pub mod composer;
#[cfg(feature = "deno")]
pub mod deno;
#[cfg(feature = "dotnet")]
pub mod dotnet;
#[cfg(feature = "gem")]
pub mod gem;
#[cfg(feature = "go")]
pub mod go;
#[cfg(feature = "jbang")]
pub mod jbang;
#[cfg(feature = "luarocks")]
pub mod luarocks;
#[cfg(feature = "mint")]
pub mod mint;
#[cfg(feature = "mix")]
pub mod mix;
#[cfg(feature = "npm")]
pub mod npm;
#[cfg(feature = "pnpm")]
pub mod pnpm;
#[cfg(feature = "rv")]
pub mod rv;
#[cfg(feature = "uv")]
pub mod uv;

#[allow(dead_code)]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
