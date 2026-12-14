# neotales-ospm-archives

Feature-gated MIT crate for platform release selection (`release`), verified HTTPS
download, bounded archive extraction, and raw HTTPS binary installation
(`archive`), GitHub releases (`github`), GitLab releases (`gitlab`), and Aqua
registry recipes (`aqua`).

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

**Match target assets, verify checksums, and extract archives or raw binaries
safely.** 🎯 Downloads enforce HTTPS with DNS-pinned non-global IP rejection,
constant-time SHA-256 verification before extraction or persistence, bounded
decompression, and path-traversal checks.

The core re-export is always available:

```rust
use neotales_ospm_archives::core::PackageName;

let name = PackageName::new("ripgrep").expect("valid package name");
assert_eq!(name.as_str(), "ripgrep");
```

Feature-gated release selection:

```rust
#[cfg(feature = "release")]
{
    use neotales_ospm_archives::release::Target;

    let target = Target::new("linux", "x86_64");
    assert_eq!(target.os, "linux");
    assert_eq!(target.arch, "x86_64");
}
```

Verified offline archive/binary installation surface:

```rust
#[cfg(feature = "archive")]
{
    use neotales_ospm_archives::archive::{BinaryInstallRequest, install_binary_reader};
    use std::io::Cursor;

    let dir = std::env::temp_dir().join(format!(
        "neotales-ospm-archives-doc-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    // SHA-256 of b"hello".
    let digest = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let request = BinaryInstallRequest::new(&dir, "hello.txt", digest);
    let path = install_binary_reader(Cursor::new(b"hello".as_slice()), &request).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}
```

GitHub and GitLab release clients can be configured offline without a request:

```rust
#[cfg(feature = "github")]
{
    use neotales_ospm_archives::github::Github;

    let _client = Github::with_api_base("https://api.github.com/").unwrap();
}
```

```rust
#[cfg(feature = "gitlab")]
{
    use neotales_ospm_archives::gitlab::Gitlab;

    let _client = Gitlab::with_api_base("https://gitlab.com/api/v4/").unwrap();
}
```

Aqua recipe parsing is offline too:

```rust
#[cfg(feature = "aqua")]
{
    use neotales_ospm_archives::aqua::Registry;

    let registry = Registry::parse("packages: []").unwrap();
    assert!(registry.package("org/app").is_err());
}
```

## Resource limits ⚖️

- Download: 512 MiB default (`DEFAULT_DOWNLOAD_LIMIT`); oversized
  `Content-Length` is rejected before reading.
- Extracted file: 256 MiB default (`DEFAULT_FILE_LIMIT`).
- Tar scan budget: 2 GiB default (`DEFAULT_SCAN_LIMIT`), covering skipped
  members, headers, padding, and metadata across executable and script scans.
- ZIP metadata: the `zip` parser bounds central-directory pre-allocation before
  entries are parsed, this crate rejects more than 65,536 parsed entries, and
  duplicate member names are rejected.
- Tar metadata: 64 KiB default (`DEFAULT_METADATA_LIMIT`) per GNU long-name or
  long-link member; PAX extended headers and GNU sparse members are rejected.
- XZ decoder memory: 128 MiB; regex selection patterns: 64 KiB of NFA/DFA.
- Temporary disk: the downloaded archive is staged in the OS temporary
  directory while hashing, extracted files are staged in the destination
  directory, and an optional archive script is staged in a private temporary
  directory. The SHA-256 is verified before extraction or `persist_noclobber`.
- Network: HTTPS only, no embedded credentials, at most 10 redirects, and
  every DNS answer is validated against the shared IANA non-global IP blocklist
  before connecting.

## Features ⚙️

- `release`: deterministic OS/arch release asset matching
- `archive`: verified HTTPS fetch, bounded zip / tar / gzip / xz / bzip2 extraction, and verified raw HTTPS binary installation
- `github`: GitHub release API client and asset downloader
- `gitlab`: GitLab release API client and asset downloader
- `aqua`: Aqua standard registry YAML parser and recipe installer with bounded YAML budgets
- `all`: enables every feature in this crate

## Licence 📄

Licensed under [MIT](https://github.com/neotales/rs-ospm/blob/dev/archives/LICENSE.md).

Copyright (c) 2026 [Neotales](https://github.com/neotales) and [x0craft](https://github.com/x0craft).
