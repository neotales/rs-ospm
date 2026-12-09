# neotales-ospm-windows

Feature-gated MIT Windows package managers, lightweight COM/WinRT FFI, and installer orchestration.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

<!-- badges: crates.io, docs.rs, CI. Add after the first release. -->

## Install 📦

```sh
cargo add neotales-ospm-windows --features winget-cli
```

The first release (`0.0.0-alpha.0`) has not been published yet. All backends
default to disabled (`default = []`).

## What you can do 🚀

**Drive Windows package managers and installers cleanly.** 🪟 CLI backends
validate arguments against Windows batch-wrapper metacharacters, enforce bounded
output capture and timeouts, and never invoke a shell.

```rust,no_run
use neotales_ospm_windows::core::{Install, PackageName};
use neotales_ospm_windows::winget_cli::Winget;

let winget = Winget::new().with_accept_agreements(true);
let package = PackageName::new("Git.Git").expect("valid name");
winget.install(&package)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Features ⚙️

- `winget-native`: lightweight COM/WinRT FFI over `ole32.dll` and `combase.dll`
- `winget-cli`, `chocolatey-cli`, `scoop-cli`: explicit CLI backends
- `installers-local` / `installers-https` (`win-installer`): verified MSI (including `/a` admin portable extraction), MSIX/AppX OPC ZIP, NSIS, Inno Setup, Squirrel, and WiX Burn
- `all`: enables every backend in this crate

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
