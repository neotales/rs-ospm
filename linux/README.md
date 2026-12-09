# neotales-ospm-linux

Feature-gated MIT Linux package manager CLI backends and dynamic LGPL shim clients.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

<!-- badges: crates.io, docs.rs, CI. Add after the first release. -->

## Install 📦

```sh
cargo add neotales-ospm-linux --features apt-cli
```

The first release (`0.0.0-alpha.0`) has not been published yet. All backends
default to disabled (`default = []`) so callers only compile what they enable.

## What you can do 🚀

**Invoke Linux package managers without a shell.** 🐧 CLI backends execute
system tools directly with bounded output capture, timeouts, flag checks, and no
implicit `sudo` escalation. Native shim clients load `neotales-ospm-linux-shims`
dynamically from a validated absolute library path.

```rust,no_run
use neotales_ospm_linux::apt_cli::Apt;
use neotales_ospm_linux::core::{List, QueryOptions};

let apt = Apt::new();
let installed = apt.list("curl", &QueryOptions::default())?;
println!("Found {} matching package(s)", installed.len());
# Ok::<(), neotales_ospm_linux::apt_cli::PackageError>(())
```

## Features ⚙️

- **CLI backends:** `apt-cli`, `pacman-cli`, `dnf-cli`, `yum-cli`, `flatpak-cli`, `aur`
- **Presets:** `all-cli` (all CLI backends except AUR), `all` (every CLI and native client)
- **Dynamic LGPL shim clients:** `apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
