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

The core traits are always available:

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

Feature-gated modules re-export their backend crates:

```rust
#[cfg(feature = "archives")]
{
    let target = neotales_ospm::archives::release::Target::new("linux", "x86_64");
    assert_eq!(target.arch, "x86_64");
}
```

```rust
#[cfg(feature = "linux")]
{
    let _ = std::any::type_name::<neotales_ospm::linux::apt_cli::Apt>();
}
```

```rust
#[cfg(feature = "unix")]
{
    let _ = std::any::type_name::<neotales_ospm::unix::brew::Brew>();
}
```

```rust
#[cfg(feature = "windows")]
{
    let _ = std::any::type_name::<neotales_ospm::windows::winget_cli::Winget>();
}
```

```rust
#[cfg(feature = "lang-tools")]
{
    let _ = std::any::type_name::<neotales_ospm::lang_tools::cargo::Cargo>();
}
```

## Facade granularity ⚙️

The facade is intentionally **coarse-grained**. Each domain feature
(`archives`, `lang-tools`, `linux`, `unix`, `windows`) re-exports its backend
crate with that crate's `all` feature enabled — for example `features =
["lang-tools"]` compiles every language-tool backend, not one selected tool.
For fine-grained control over dependencies, features, and binary size, depend
directly on the specific backend crate (`neotales-ospm-archives` with
`features = ["archive"]`, `neotales-ospm-lang-tools` with
`features = ["cargo", "uv"]`, and so on).

## Features ⚙️

- `archives`: re-exports `neotales-ospm-archives` as `archives` (with `all` features)
- `lang-tools`: re-exports `neotales-ospm-lang-tools` as `lang_tools` (with `all` features)
- `linux`: re-exports `neotales-ospm-linux` as `linux` (with `all` features)
- `unix`: re-exports `neotales-ospm-unix` as `unix` (with `all` features)
- `windows`: re-exports `neotales-ospm-windows` as `windows` (with `all` features)
- `all`: enables all five coarse domain modules

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/ospm/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
