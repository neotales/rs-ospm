# neotales-ospm-linux-shims

Feature-gated LGPL-2.1-or-later C ABI shims for read-only native Linux package
database queries (`libapt-pkg`, `libalpm`, `librpm`, and `libflatpak`).

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-linux-shims.svg)](https://crates.io/crates/neotales-ospm-linux-shims)
[![docs.rs](https://docs.rs/neotales-ospm-linux-shims/badge.svg)](https://docs.rs/neotales-ospm-linux-shims)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-linux-shims --features pacman
```

All features default to disabled (`default = []`).

## What you can do 🚀

**Isolate LGPL/GPL native libraries behind a `cdylib` boundary.** 🛡️ Keeping
these shims separate from `neotales-ospm-linux` allows MIT downstream callers
to load the compiled shared library dynamically via `dlopen` without statically
linking `libapt-pkg`, `libalpm`, `librpm`, or `libflatpak`. Each shim serializes
its own native library calls with a shim-local mutex; that lock does not
coordinate with other users of the same native C library (another shim copy or
statically linked libapt-pkg) in the process, so callers must still serialize
process-wide access themselves.

```rust
#[cfg(feature = "pacman")]
fn main() {
    use neotales_ospm_linux_shims::pacman::neotales_ospm_pacman_abi_version;

    assert_eq!(neotales_ospm_pacman_abi_version(), 1);
}

#[cfg(not(feature = "pacman"))]
fn main() {}
```

### Building and distributing the shared library

The runtime artifact is the standalone `cdylib` built with Cargo:

```sh
cargo build --release -p neotales-ospm-linux-shims \
  --no-default-features --features pacman,rpm,flatpak
```

Ship the resulting `target/release/libneotales_ospm_linux_shims.so` alongside
your application and load it from an absolute path at runtime. The crate also
exposes an `rlib` target, but that target exists only for internal workspace
integration and Rust documentation tests. Downstream MIT crates should not
statically link the `rlib`; doing so would bypass the dynamic boundary and
statically bind the native package manager libraries into the process.

### LGPL/GPL review and replacement guidance

This crate is licensed LGPL-2.1-or-later. The native libraries it loads are
separately licensed (`libapt-pkg` and `libalpm` are GPL-2.0-or-later, while
`librpm` and `libflatpak` are dual/LGPL-compatible); dynamic loading does not
relicense those libraries or remove your distribution obligations. Review the
LGPL and GPL terms for the shim and for every native library you ship,
including source/notice availability and relinking requirements, before
distributing a binary.

Because the interface is a documented C ABI loaded with `dlopen`, users and
distributors can build a modified shim from the LGPL source or supply their own
ABI-compatible replacement shared library, and point the MIT client at that
replacement at runtime without changing the client crate. For GPL native
libraries, keep the replacement compatible with the user's ability to relink
against their own copies and consult legal counsel for product-specific
distribution questions.

## Features ⚙️

- `apt-native`: C++ `apt-pkg-native` bridge (`target_os = "linux"` only, needs `libapt-pkg-dev`)
- `flatpak`: dynamic `libflatpak` wrapper (`dlopen`)
- `pacman`: dynamic `libalpm` wrapper (`dlopen`)
- `rpm`: dynamic `librpm` wrapper (`dlopen`)
- `all-dynamic`: enables `flatpak`, `pacman`, and `rpm`
- `all`: enables `all-dynamic` plus `apt-native`

## Licence 📄

Licensed under [LGPL-2.1-or-later](https://github.com/neotales/rs-ospm/blob/dev/linux-shims/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
