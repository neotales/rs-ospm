//! Feature-gated umbrella crate for programming-language tool OSPM backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "cabal")]
pub use neotales_ospm_cabal_cli as cabal;
#[cfg(feature = "cargo")]
pub use neotales_ospm_cargo_cli as cargo;
#[cfg(feature = "composer")]
pub use neotales_ospm_composer_cli as composer;
#[cfg(feature = "dotnet")]
pub use neotales_ospm_dotnet_tool as dotnet;
#[cfg(feature = "gem")]
pub use neotales_ospm_gem_cli as gem;
#[cfg(feature = "go")]
pub use neotales_ospm_go_cli as go;
#[cfg(feature = "jbang")]
pub use neotales_ospm_jbang_cli as jbang;
#[cfg(feature = "luarocks")]
pub use neotales_ospm_luarocks_cli as luarocks;
#[cfg(feature = "mint")]
pub use neotales_ospm_mint_cli as mint;
#[cfg(feature = "mix")]
pub use neotales_ospm_mix_escript as mix;
#[cfg(feature = "pnpm")]
pub use neotales_ospm_pnpm_cli as pnpm;
#[cfg(feature = "rv")]
pub use neotales_ospm_rv_tool as rv;
#[cfg(feature = "uv")]
pub use neotales_ospm_uv_tool as uv;
