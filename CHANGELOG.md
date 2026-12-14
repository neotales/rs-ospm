# Changelog

All notable changes to this workspace are recorded here. The eight publishable
crates share one version and are released from one `v*` tag.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows Semantic Versioning.

## [Unreleased]

Changes gathered for the `0.1.0` graduation release:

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
  domains, and Linux shim features.
- Tagged dependency audit job and sparse-index checksum verification in
  `release.yml`; manual dispatch runs checks only and never publishes.
- `AGENTS.md` and this `CHANGELOG.md`.

### Changed

- Upgraded `neotales-exec` from `0.0.0-alpha.3` to `0.1` across the archives,
  Linux, Windows, Unix, and language-tool crates.
- Made `neotales-exec` optional in `neotales-ospm-unix`, enabled only by
  individual backend features (`brew`, `macports-cli`, `freebsd-ports`,
  `pkgin`), so `--no-default-features` has no `neotales-exec` dependency.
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

## [0.1.0] - pending

Final `0.1.0` release section. The `Unreleased` entries above move here when the
lockstep version bump is applied; dates and issue references are filled in by
the release run.

[Unreleased]: https://github.com/neotales/rs-ospm/compare/v0.0.0-alpha.2...HEAD
