# neotales-ospm

Unified MIT facade crate re-exporting `neotales-ospm-core` along with
feature-gated modules for `linux`, `windows`, `unix`, `lang_tools`, and `archives`.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm.svg)](https://crates.io/crates/neotales-ospm)
[![docs.rs](https://docs.rs/neotales-ospm/badge.svg)](https://docs.rs/neotales-ospm)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm --features archives,lang-tools
```

All backend crates default to disabled (`default = []`).

## What you can do 🚀

**Pull only the OSPM domain crates you need from one dependency.** 🧩 Every
re-exported backend remains MIT-licensed; LGPL-2.1-or-later native C ABI shims
remain separate in `neotales-ospm-linux-shims`.

```rust
use neotales_ospm::core::{Install, PackageName};

fn install_tool<M: Install>(manager: &M, name: &str) -> Result<(), Box<dyn std::error::Error>>
where
    M::Error: std::error::Error + 'static,
{
    let package = PackageName::new(name)?;
    manager.install(&package)?;
    Ok(())
}
```

## Features ⚙️

- `archives`: re-exports `neotales-ospm-archives` as `archives` (with `all` features)
- `lang-tools`: re-exports `neotales-ospm-lang-tools` as `lang_tools` (with `all` features, including `bun`, `cargo`, `pipx`, `uv`, etc.)
- `linux`: re-exports `neotales-ospm-linux` as `linux` (with `all` features, including `apk-cli`, `apt-cli`, `dnf-cli`, `zypper-cli`, etc.)
- `unix`: re-exports `neotales-ospm-unix` as `unix` (with `all` features, including `brew`, `macports-cli`, `freebsd-ports`, `pkgin`)
- `windows`: re-exports `neotales-ospm-windows` as `windows` (with `all` features)
- `all`: enables all five domain modules

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
