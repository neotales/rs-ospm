# neotales-ospm-unix

Feature-gated MIT package management CLI backends for macOS (`brew`, `macports-cli`),
FreeBSD (`freebsd-pkg`, `freebsd-ports`), and NetBSD (`pkgin`).

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-unix.svg)](https://crates.io/crates/neotales-ospm-unix)
[![docs.rs](https://docs.rs/neotales-ospm-unix/badge.svg)](https://docs.rs/neotales-ospm-unix)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-unix --features brew
```

All backends default to disabled (`default = []`).

## What you can do 🚀

**Drive Homebrew, MacPorts, FreeBSD binary `pkg`, FreeBSD Ports, and NetBSD pkgin without a shell.** 🍺 Every
command runs directly with bounded output capture, timeouts, flag checks, and
explicit non-interactive flags where supported.

```rust,no_run
# #[cfg(feature = "brew")]
# fn main() -> Result<(), neotales_ospm_unix::brew::BrewError> {
use neotales_ospm_unix::brew::Brew;

let brew = Brew::new();
let installed = brew.installed()?;
println!("Installed formulae: {}", installed.formulae.len());
# Ok(())
# }
# #[cfg(not(feature = "brew"))]
# fn main() {}
```

## Features ⚙️

- `brew`: Homebrew formulae and casks (parses Homebrew v2 JSON output)
- `macports-cli`: MacPorts CLI (`port`), with `port sync` for source refresh and explicit `selfupdate()`
- `freebsd-pkg`: FreeBSD binary package manager (`pkg`) lifecycle backend
- `freebsd-ports`: FreeBSD `pkg` / ports tree source-build integration
- `pkgin`: NetBSD pkgsrc binary package manager (`pkgin`, opt-in `with_assume_yes(true)` for `-y`)

### NetBSD `pkgin` bulk upgrades

Upstream NetBSD `pkgin upgrade <pkg>` ignores the package operand and upgrades the
entire system. `Pkgin` therefore intentionally does **not** implement the portable
`Update` trait; use the explicit bulk `Pkgin::upgrade_all()` or
`Pkgin::full_upgrade()` methods instead.

- `all`: enables every backend in this crate

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/unix/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
