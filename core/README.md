# neotales-ospm-core

Portable capability traits and validated package names for operating system package managers.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

<!-- badges: crates.io, docs.rs, CI. Add after the first release. -->

## Install 📦

```sh
cargo add neotales-ospm-core
```

The first release (`0.0.0-alpha.0`) has not been published yet.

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
