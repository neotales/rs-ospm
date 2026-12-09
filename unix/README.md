# neotales-ospm-unix

Feature-gated MIT package management CLI backends for macOS (`brew`, `macports-cli`),
FreeBSD (`freebsd-ports`), and NetBSD (`pkgin`).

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

**Drive Homebrew, MacPorts, FreeBSD Ports, and NetBSD pkgin without a shell.** 🍺 Every
command runs directly with bounded output capture, timeouts, flag checks, and
explicit non-interactive flags where supported.

```rust,no_run
use neotales_ospm_unix::brew::Brew;

let brew = Brew::new();
let installed = brew.installed()?;
println!("Installed formulae: {}", installed.formulae.len());
# Ok::<(), neotales_ospm_unix::brew::BrewError>(())
```

## Features ⚙️

- `brew`: Homebrew formulae and casks (parses Homebrew v2 JSON output)
- `macports-cli`: MacPorts CLI (`port`)
- `freebsd-ports`: FreeBSD `pkg` / ports tree integration
- `pkgin`: NetBSD pkgsrc binary package manager (`pkgin`, opt-in `with_assume_yes(true)` for `-y`)
- `all`: enables every backend in this crate

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
