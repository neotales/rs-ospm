# neotales-ospm-linux-shims

Feature-gated LGPL-2.1-or-later C ABI shims for read-only native Linux package
database queries (`libapt-pkg`, `libalpm`, `librpm`, and `libflatpak`).

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-linux-shims.svg)](https://crates.io/crates/neotales-ospm-linux-shims)
[![docs.rs](https://docs.rs/neotales-ospm-linux-shims/badge.svg)](https://docs.rs/neotales-ospm-linux-shims)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-linux-shims --features pacman
```

All features default to disabled (`default = []`).

## What you can do 🚀

**Isolate LGPL/GPL native libraries behind a `cdylib` boundary.** 🛡️ Keeping
these shims separate from `neotales-ospm-linux` allows MIT downstream callers
to load the compiled shared library dynamically via `dlopen` without statically
linking `libapt-pkg`, `libalpm`, `librpm`, or `libflatpak`.

```rust
use neotales_ospm_linux_shims::pacman::neotales_ospm_pacman_abi_version;

assert_eq!(neotales_ospm_pacman_abi_version(), 1);
```

## Features ⚙️

- `apt-native`: C++ `apt-pkg-native` bridge (`target_os = "linux"` only, needs `libapt-pkg-dev`)
- `flatpak`: dynamic `libflatpak` wrapper (`dlopen`)
- `pacman`: dynamic `libalpm` wrapper (`dlopen`)
- `rpm`: dynamic `librpm` wrapper (`dlopen`)
- `all-dynamic`: enables `flatpak`, `pacman`, and `rpm`
- `all`: enables `all-dynamic` plus `apt-native`

## Licence 📄

Licensed under [LGPL-2.1-or-later](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
