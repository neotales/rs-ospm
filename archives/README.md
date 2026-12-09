# neotales-ospm-archives

Feature-gated MIT crate for platform release selection (`release`), verified HTTPS
download and bounded archive extraction (`archive`), GitHub releases (`github`),
GitLab releases (`gitlab`), and Aqua registry recipes (`aqua`).

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm-archives.svg)](https://crates.io/crates/neotales-ospm-archives)
[![docs.rs](https://docs.rs/neotales-ospm-archives/badge.svg)](https://docs.rs/neotales-ospm-archives)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install 📦

```sh
cargo add neotales-ospm-archives --features release
```

All features default to disabled (`default = []`).

## What you can do 🚀

**Match target assets, verify checksums, and extract archives safely.** 🎯
Downloads enforce HTTPS with private/loopback IP rejection, constant-time
SHA-256 verification, bounded decompression, and path-traversal checks.

```rust
use neotales_ospm_archives::release::Target;

let target = Target::current();
assert!(!target.os.is_empty());
assert!(!target.arch.is_empty());
```

## Features ⚙️

- `release`: deterministic OS/arch/libc release asset matching
- `archive`: verified HTTPS fetch and bounded zip / tar / gzip / xz / bzip2 extraction
- `github`: GitHub release API client and asset downloader
- `gitlab`: GitLab release API client and asset downloader
- `aqua`: Aqua standard registry YAML parser and recipe installer
- `all`: enables every feature in this crate

## Licence 📄

Licensed under [MIT](LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
