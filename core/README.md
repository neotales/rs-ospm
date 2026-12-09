# neotales-ospm-core

Portable capability traits and validated package names for operating system package managers.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-core.svg)](https://crates.io/crates/neotales-ospm-core)
[![docs.rs](https://docs.rs/neotales-ospm-core/badge.svg)](https://docs.rs/neotales-ospm-core)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-core
```

## What you can do 🚀

**Write against a capability.** 🧰 Backends supply their own error type and
only implement the capabilities they support.

```rust
use neotales_ospm_core::{Install, PackageName};

fn install_curl<M: Install>(manager: &M) -> Result<(), M::Error> {
    let package = PackageName::new("curl").expect("valid name");
    manager.install(&package)
}
```

**Separate read, mutation, and source operations.** 🔍 `List` and `Search`
accept a query string and `QueryOptions`, returning `Package` records with
`name`, `version`, and backend `metadata`. `Install`, `Remove`, `Update`,
`UpdateSources`, `Sources`, `Pin`, and `InstallFile` model distinct operations so
each backend only exposes what the underlying manager supports.

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
