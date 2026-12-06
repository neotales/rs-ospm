# Bundling, Feature Gating, and Binary Size Guide

`rs-ospm` organizes its crates into four dependency-weight tiers so downstream CLIs and
libraries only link the crates they enable.

## Dependency Weight Tiers

| Tier | Crates | Extra Crates Pulled | Binary Size Impact |
| --- | --- | --- | --- |
| **Tier 0 (`core` only)** | `core`, `dnf-cli`, `yum-cli`, `flatpak-cli`, `scoop-cli`, `chocolatey-cli`, `winget-cli`, `freebsd-ports`, `macports-cli`, `cargo-tool`, `go-tool`, `dotnet-tool`, `gem-cli`, `mint-cli`, `jbang-cli`, `mix-escript`, `cabal-cli`, `luarocks-cli` | None (pure `std::process`) | Negligible (~few KB per backend) |
| **Tier 0.5 (`+ serde_json`)** | `pnpm`, `uv-tool`, `rv-tool`, `composer-cli` | `serde` / `serde_json` | Tiny (~50-100 KB shared across workspace) |
| **Tier 1 (`+ libloading` FFI)** | `winget`, `apt`, `pacman`, `rpm`, `flatpak` | `libloading` (`0.8`) only; `winget` loads `ole32.dll`/`combase.dll` on Windows with no `windows-rs` metadata crate | Minimal (~15 KB vs several MB for full WinRT bindings) |
| **Tier 2 (`+ zip/tar/compression`)** | `archive`, `win-installer` (local portable) | `zip`, `tar`, `flate2`, `xz2`, `bzip2`, `sha2` | Moderate (C `liblzma`/`bzip2` in `archive`; `win-installer` uses pure-Rust `zip` + `sha2`) |
| **Tier 3 (`+ HTTPS / rustls`)** | `github`, `gitlab`, `aqua`, `aur`, `archive`, `win-installer` | `reqwest` (`rustls-tls`), `rustls`, `tokio` | Largest stack (~2-4 MB stripped); shared once across all enabled HTTP crates |

## Feature-Gated Bundle Crates

Downstream workspaces can depend on umbrella crates with `default = []` and opt into exact
features so Rust/LLVM LTO strips everything disabled:

- `neotales-ospm-lang-tools` (`bundles/lang-tools/`)
- `neotales-ospm-linux` (`bundles/linux/`)
- `neotales-ospm-windows` (`bundles/windows/`)
- `neotales-ospm-macos` (`bundles/macos/`)
- `neotales-ospm-archives` (`bundles/archives/`)

## LGPL Shim Separation

`apt-shim`, `pacman-shim`, `rpm-shim`, and `flatpak-shim` are intentionally excluded from
every MIT bundle crate (`bundles/*`). Build those `cdylib` shims separately if shipping native
queries, and load them dynamically at runtime via the MIT client crates (`apt`, `pacman`,
`rpm`, `flatpak`).
