# neotales-ospm-linux

Feature-gated MIT Linux package manager CLI backends and dynamic LGPL shim clients.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-linux.svg)](https://crates.io/crates/neotales-ospm-linux)
[![docs.rs](https://docs.rs/neotales-ospm-linux/badge.svg)](https://docs.rs/neotales-ospm-linux)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-linux --features apt-cli
```

All backends default to disabled (`default = []`) so callers only compile what they enable.

## What you can do 🚀

**Invoke Linux package managers without a shell.** 🐧 CLI backends execute
system tools directly with bounded output capture, timeouts, flag checks, and no
implicit `sudo` escalation. Native shim clients load `neotales-ospm-linux-shims`
dynamically from a validated absolute library path.

```rust,no_run
#[cfg(feature = "apt-cli")]
fn main() -> Result<(), neotales_ospm_linux::apt_cli::PackageError> {
    use neotales_ospm_linux::apt_cli::Apt;
    use neotales_ospm_linux::core::{List, QueryOptions};

    let apt = Apt::new();
    let installed = apt.list("curl", &QueryOptions::default())?;
    println!("Found {} matching package(s)", installed.len());
    Ok(())
}

#[cfg(not(feature = "apt-cli"))]
fn main() {}
```

## Features ⚙️

- **CLI backends:** `apk-cli`, `apt-cli`, `pacman-cli`, `dnf-cli`, `yum-cli`, `zypper-cli`, `flatpak-cli`, `aur`
- **Presets:** `all-cli` (all CLI backends except AUR), `all` (every CLI and native client)
- **Dynamic LGPL shim clients:** `apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/linux/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
