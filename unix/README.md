# neotales-ospm-unix

Feature-gated MIT package management CLI backends for macOS (`brew`, `macports-cli`)
and FreeBSD (`freebsd-ports`).

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

<!-- badges: crates.io, docs.rs, CI. Add after the first release. -->

## Install 📦

```sh
cargo add neotales-ospm-unix --features brew
```

The first release (`0.0.0-alpha.0`) has not been published yet. All backends
default to disabled (`default = []`).

## What you can do 🚀

**Drive Homebrew, MacPorts, and FreeBSD Ports without a shell.** 🍺 Every
command runs directly with bounded output capture, timeouts, flag checks, and
non-interactive defaults where supported.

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
- `all`: enables every backend in this crate

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
