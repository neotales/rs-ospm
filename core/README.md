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

**Build options safely.** 🛡️ `QueryOptions` and `ActionOptions` are
non-exhaustive; construct them through their builders, and share the same
redaction and SSRF helpers across backends.

```rust
use neotales_ospm_core::{
    PackageName, QueryOptions, is_localhost_hostname, is_non_global_ip, sanitize_stderr,
};

let name = PackageName::new("curl").expect("valid name");
assert_eq!(name.as_str(), "curl");

let options = QueryOptions::new()
    .with_version("8.5.0")
    .with_flag("--quiet");
assert_eq!(options.version.as_deref(), Some("8.5.0"));
assert_eq!(options.flags, vec!["--quiet"]);

let sanitized = sanitize_stderr("fetch https://user:secret@example.org/pkg failed");
assert!(!sanitized.contains("secret"));
assert!(sanitized.contains("https://[REDACTED]@example.org/pkg"));

assert!(is_non_global_ip("169.254.169.254".parse().unwrap()));
assert!(is_localhost_hostname("LOCALHOST."));
```

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
