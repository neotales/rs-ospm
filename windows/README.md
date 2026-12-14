# neotales-ospm-windows

Feature-gated MIT Windows package managers, lightweight COM/WinRT FFI, and installer orchestration.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-windows.svg)](https://crates.io/crates/neotales-ospm-windows)
[![docs.rs](https://docs.rs/neotales-ospm-windows/badge.svg)](https://docs.rs/neotales-ospm-windows)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-windows --features winget-cli
```

All backends default to disabled (`default = []`).

## What you can do 🚀

**Drive Windows package managers and installers cleanly.** 🪟 CLI backends
validate arguments against Windows batch-wrapper metacharacters, enforce bounded
output capture and timeouts, and never invoke a shell except where documented:
Scoop and Chocolatey `.cmd` batch wrappers are started by the platform command
interpreter with metacharacter restrictions, and MSIX/AppX installation invokes
`powershell.exe` directly for `Add-AppxPackage`.

```rust,no_run
# #[cfg(feature = "winget-cli")]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use neotales_ospm_windows::core::{Install, PackageName};
use neotales_ospm_windows::winget_cli::Winget;

let winget = Winget::new().with_accept_agreements(true);
let package = PackageName::new("Git.Git").expect("valid name");
winget.install(&package)?;
# Ok(())
# }
# #[cfg(not(feature = "winget-cli"))]
# fn main() {}
```

## Features ⚙️

- `winget-native`: lightweight COM/WinRT FFI over `ole32.dll` and `combase.dll`
- `winget-cli`, `chocolatey-cli`, `scoop-cli`: explicit CLI backends
- `installers-local` / `installers-https` (`win-installer`): verified MSI (including `/a` admin portable extraction), MSIX/AppX OPC ZIP, NSIS, Inno Setup, Squirrel, and WiX Burn
- `all`: enables every backend in this crate

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/windows/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
