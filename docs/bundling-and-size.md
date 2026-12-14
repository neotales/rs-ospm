# Bundling, Feature Gating, and Binary Size Guide

`rs-ospm` consolidates its publishable surface into **8 crates** (7 MIT + 1 LGPL shim
crate), all defaulting to `default = []` so callers only compile and link the exact
modules and dependency trees they enable.

## Dependency Weight Tiers

| Tier | Feature Modules | Extra Crates Pulled | Binary Size Impact |
| --- | --- | --- | --- |
| **Tier 0 (`core` + `neotales-exec`)** | CLI backends in `linux` (`*-cli`), `windows` (`*-cli`), `unix` (`macports-cli`, `freebsd-ports`, `pkgin`), `lang-tools` (`cabal`, `cargo`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `uv`), `archives::release` | `neotales-exec` 0.1 for CLI process execution (optional per backend; `archives::release` has no process dependency) | Negligible (~few KB per module plus the small `neotales-exec` crate; LTO strips unreferenced functions) |
| **Tier 0.5 (`+ serde` / `serde_json`)** | `unix::brew`, `lang-tools` (`bun`, `composer`, `pipx`, `pnpm`, `rv`) | `serde` / `serde_json` | Tiny (~50–100 KB shared across workspace) |
| **Tier 1 (`+ libloading` FFI)** | `windows::winget-native` (`cfg(windows)` `ole32`/`combase`), `linux::*-native` (`apt`, `pacman`, `rpm`, `flatpak`) | `libloading` (`0.9`) only — no `windows-rs` metadata crate | Minimal (~15 KB vs several MB for full WinRT bindings) |
| **Tier 2 (`+ zip` / `sha2`)** | `windows::installers-local` (MSI `/a` admin extract, MSIX/AppX OPC ZIP extract, Squirrel `.nupkg`, NSIS, Inno, WiX Burn; HTTPS download methods remain gated behind `installers-https`) | Pure-Rust `zip`, `sha2`, `tempfile`, `neotales-exec`, `flate2`, and `reqwest` (compiled so `WinInstallerError` variants are feature-independent; no HTTPS methods are built) | Small–Moderate (~150 KB for the Windows extractor) |
| **Tier 3 (`+ HTTPS / rustls / tar`)** | `windows::installers-https`, `linux::aur`, `archives::{archive,github,gitlab,aqua}` (all `archives` features other than `release`, which is Tier 0; includes raw HTTPS binary install and DNS-pinned SSRF checks) | `reqwest` (`rustls`), `rustls`, `tar`, `flate2`, `xz2`, `bzip2`, `serde-saphyr` | Largest stack (~2–4 MB stripped, shared once across workspace) |

## Usage

- Depend on **`neotales-ospm`** for a single entry point (e.g. `features = ["lang-tools"]`),
  or depend directly on **`neotales-ospm-linux`**, **`neotales-ospm-windows`**,
  **`neotales-ospm-unix`**, **`neotales-ospm-lang-tools`**, or **`neotales-ospm-archives`**
  with fine-grained features (`features = ["uv", "cargo"]` or `features = ["installers-local"]`).
- **`neotales-ospm-linux-shims`** (`LGPL-2.1-or-later`) is strictly separated from `neotales-ospm`
  and `neotales-ospm-linux`; compile it as a standalone `cdylib` (`--features all-dynamic`
  or `all`) and load it dynamically at runtime via `neotales-ospm-linux::{apt,pacman,rpm,flatpak}`.
- **`neotales-exec`** is a workspace dependency (`0.1`) and is optional in crates whose features
  select process backends (`archives::archive`, Linux/Windows/Unix CLI features, and
  `lang-tools` tool features). `--no-default-features` therefore pulls no `neotales-exec`
  dependency, and `neotales-ospm-unix` enables it only per selected backend feature.
