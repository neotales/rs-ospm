# neotales-ospm-lang-tools

Feature-gated MIT crate consolidating 17 programming-language tool CLI backends:
`bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`,
`luarocks`, `mint`, `mix`, `npm`, `pipx`, `pnpm`, `rv`, and `uv`.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-lang-tools.svg)](https://crates.io/crates/neotales-ospm-lang-tools)
[![docs.rs](https://docs.rs/neotales-ospm-lang-tools/badge.svg)](https://docs.rs/neotales-ospm-lang-tools)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-lang-tools --features cargo
```

All backends default to disabled (`default = []`) so callers only compile what they enable.

## What you can do 🚀

**Invoke language toolchains directly with bounded I/O and input checks.** 🛠️
Commands execute directly through `neotales-exec` with capture limits,
timeouts, flag validation, redacted stderr errors, and Windows batch-wrapper
metacharacter checks.

```rust,no_run
# #[cfg(feature = "cargo")]
# fn main() -> Result<(), neotales_ospm_lang_tools::cargo::CargoError> {
use neotales_ospm_lang_tools::cargo::Cargo;
use neotales_ospm_lang_tools::core::{Install, PackageName};

let cargo = Cargo::new();
let package = PackageName::new("ripgrep").expect("valid crate name");
cargo.install(&package)?;
# Ok(())
# }
# #[cfg(not(feature = "cargo"))]
# fn main() {}
```

## Provider-specific `QueryOptions::extra` keys

Unknown keys are rejected by each backend rather than silently ignored. The
keys implemented by this crate are:

| Key | Type | Backend | Range / effect |
| --- | --- | --- | --- |
| `limit` | `u32` | `npm` search | `1..=250`, passed as npm's `--searchlimit` |
| `limit` | `u32` | `cargo` search | `1..=100`, passed as Cargo's `--limit` |
| `take` | `u32` | `dotnet` tool search | `1..=100`, passed as `--take` |

`pnpm` search uses the typed `SearchOptions` builder instead of
`QueryOptions::extra`.

## Features ⚙️

- **Backends:** `bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `pipx`, `pnpm`, `rv`, `uv`
- **Bundles:** `js` (`bun`, `deno`, `npm`, `pnpm`), `ruby` (`gem`, `rv`), `all`

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/lang-tools/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
