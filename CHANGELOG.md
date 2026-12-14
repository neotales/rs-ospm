# Changelog

All notable changes to this workspace are recorded here. The eight publishable
crates share one version and are released from one `v*` tag.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows Semantic Versioning.

## [Unreleased]

## [0.1.0] - 2026-12-14

First graduation release of the eight lockstep publishable crates.

### Added

- Root `[workspace.dependencies]` table with exact lockstep pins for every
  internal sibling crate.
- docs.rs metadata for all eight publishable crates; `neotales-ospm-linux-shims`
  documents its dynamic `pacman`, `rpm`, and `flatpak` shims because
  `apt-native` needs system C++ headers unavailable on docs.rs.
- VaelJS `v0.0.0-alpha.15` CI/release scripts:
  `.github/scripts/{check-msrv,check-release-tag,package-order,check-action-pins}.vts`
  and `tools/package-preflight.vts`, replacing inline Python in every workflow.
- Isolated feature-matrix CI/release checks covering default and
  `--no-default-features` builds for every crate, `archives` subsets, facade
  domains, Linux shim features, and the `freebsd-pkg` backend.
- Tagged dependency audit job and sparse-index checksum verification in
  `release.yml`; manual dispatch runs checks only and never publishes.
- `AGENTS.md` and this `CHANGELOG.md`.
- DNS-pinned SSRF protection for outbound downloads: HTTPS-only fetching with
  DNS resolution pinned to reject non-global IPs and localhost, plus shared
  IANA non-global IP/localhost helpers in `neotales-ospm-core`.
- Verified raw HTTPS binary installation (`install_https_binary` /
  `HttpsArchiveRecipe`) in `neotales-ospm-archives`.
- `freebsd-pkg` backend in `neotales-ospm-unix` for the FreeBSD binary `pkg`
  lifecycle.
- Shared `sanitize_stderr` helper in `neotales-ospm-core`.

### Changed

- Graduated `neotales-exec` from `0.0.0-alpha.3` to `0.1` across the archives,
  Linux, Windows, Unix, and language-tool crates.
- Made `neotales-exec` optional in `neotales-ospm-unix`, enabled only by
  individual backend features (`brew`, `macports-cli`, `freebsd-pkg`,
  `freebsd-ports`, `pkgin`), so `--no-default-features` has no `neotales-exec`
  dependency.
- Upgraded `testcontainers` to `=0.29.2`, removing `astral-tokio-tar`
  (`RUSTSEC-2026-0440`); removed all advisory ignores from `deny.toml` and
  `audit.yml`.
- Upgraded `bzip2` to `0.6` (pure-Rust `libbz2-rs-sys`, no C `bzip2-sys`),
  `libloading` to `0.9`, `zip` to `9.9` with minimal `deflate-flate2`, and
  `serde-saphyr` to `3.1` deserialize-only; removed unused `reqwest/json`
  feature forwarding.
- Added `--locked` across CI/release cargo commands; container e2e tests are not
  run on pull requests.
- Allow `bzip2-1.0.6` licence for `libbz2-rs-sys`; removed unused license
  allowances from `deny.toml`.
- Standardized `NEOTALES_OSPM_E2E` and `NEOTALES_OSPM_HOST_E2E` opt-in checks
  to require the value `1`.
- Marked option structs `#[non_exhaustive]` to freeze the public API surface for
  semver compatibility.
- Hardened `neotales-ospm-linux-shims` and Linux dynamic clients: FFI mutex and
  error handling, database error propagation, `dlopen` checks, AUR DNS pinning,
  Flatpak and DNF queries, and stderr sanitization.
- Fixed Windows installer handling: WinInstaller staging, Inno Setup exit code 8,
  CLSID updates, WinGet parser fixes, and Scoop fixes.
- Fixed `Pkgin`, `MacPorts`, `NodeRuntime`, `Cabal`, and `Mix` backend behaviour.
- Hardened VaelJS CI and release workflows.

[Unreleased]: https://github.com/neotales/rs-ospm/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/neotales/rs-ospm/compare/v0.0.0-alpha.2...v0.1.0
