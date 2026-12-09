# neotales-ospm-lang-tools

Feature-gated MIT crate consolidating 16 programming-language tool CLI backends:
`bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`,
`luarocks`, `mint`, `mix`, `npm`, `pnpm`, `rv`, and `uv`.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

<!-- badges: crates.io, docs.rs, CI. Add after the first release. -->

## Install 📦

```sh
cargo add neotales-ospm-lang-tools --features cargo
```

The first release (`0.0.0-alpha.0`) has not been published yet. All backends
default to disabled (`default = []`) so callers only compile what they enable.

## What you can do 🚀

**Invoke language toolchains directly with bounded I/O and input checks.** 🛠️
Commands execute directly through `neotales-exec` with capture limits,
timeouts, flag validation, redacted stderr errors, and Windows batch-wrapper
metacharacter checks.

```rust,no_run
use neotales_ospm_lang_tools::cargo::Cargo;
use neotales_ospm_lang_tools::core::{Install, PackageName};

let cargo = Cargo::new();
let package = PackageName::new("ripgrep").expect("valid crate name");
cargo.install(&package)?;
# Ok::<(), neotales_ospm_lang_tools::cargo::CargoError>(())
```

## Features ⚙️

- **Backends:** `bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `pnpm`, `rv`, `uv`
- **Bundles:** `js` (`bun`, `deno`, `npm`, `pnpm`), `ruby` (`gem`, `rv`), `all`

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
