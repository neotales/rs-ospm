# rs-ospm contributor notes

`neotales/rs-ospm` consolidates OS package managers, language-tool CLIs,
verified archive extraction, and Windows installers into one Rust workspace.

## Layout

This is a **virtual workspace** of nine packages; the repository root has no
package of its own. Every cargo command therefore passes `--workspace` (or names
the package) whenever it could otherwise pick one.

| Directory | Package | Licence |
| --- | --- | --- |
| `core/` | `neotales-ospm-core` | MIT |
| `linux/` | `neotales-ospm-linux` | MIT |
| `linux-shims/` | `neotales-ospm-linux-shims` | LGPL-2.1-or-later |
| `windows/` | `neotales-ospm-windows` | MIT |
| `unix/` | `neotales-ospm-unix` | MIT |
| `lang-tools/` | `neotales-ospm-lang-tools` | MIT |
| `archives/` | `neotales-ospm-archives` | MIT |
| `ospm/` | `neotales-ospm` | MIT |
| `e2e/` | `neotales-ospm-e2e` (`publish = false`) | MIT |

- `Cargo.toml` at the root holds the workspace, the shared
  `[workspace.dependencies]` table, and the lints; each crate has its own
  `Cargo.toml`, `src/`, `tests/`, and `README.md`.
- The eight publishable crates share one version and one lockstep release tag.
  Every internal sibling requirement is exact (`=X.Y.Z`), declared once in
  `[workspace.dependencies]`. `neotales-ospm-e2e` is test-only and stays
  `publish = false`.
- `linux-shims` is LGPL-2.1-or-later and isolated behind a `cdylib` boundary;
  the other publishable crates are MIT. Keep the boundary intact.
- `.github/scripts/*.vts` and `tools/*.vts` are VaelJS scripts, run with the
  pinned `vjs` installed by `.github/actions/setup-vjs`.
- `vjs tools/package-preflight.vts` packages each crate, extracts the tarball, and tests
  the extracted artifact with workspace siblings patched to the extracted copies.

## Toolchain and lints

- Pinned toolchain `1.100.0` in `rust-toolchain.toml`; MSRV `1.100`; edition
  `2024`. Do not float either to stable.
- Non-FFI crates carry `#![forbid(unsafe_code)]`.
- `missing_docs` is a workspace lint; new public items need doc comments in the
  same change.
- Every cargo command that builds the workspace passes `--locked`, so a
  dependency change arrives as a committed `Cargo.lock` diff. `cargo fmt` has
  no `--locked` flag.
- All features default to disabled (`default = []`) except where a crate has a
  documented default. Each optional feature and domain subset is tested on its
  own, because `--all-features` can hide a crate that only builds because a
  sibling enabled a feature.
- `linux-shims` `apt-native` needs system `libapt-pkg-dev` C++ headers; docs.rs
  metadata documents `pacman`, `rpm`, and `flatpak` instead.

## VaelJS scripting

- Scripts are VaelJS `.vts`, pinned to `v0.0.0-alpha.15` and run through
  `.github/actions/setup-vjs`. Do not invoke `deno`, `bun`, `uv`, or `python`.
- Use the synchronous module APIs: `readdirSync`, `readTextFileSync`,
  `writeTextFileSync`, `statSync`, `realpathSync`, `mkdirSync`, `rmSync`,
  `mkdtempSync` from `vael:fs`; `runSync`/`execSync` from `vael:exec`;
  `extractSync` from `vael:archive`. Test for a missing path with `statSync`
  inside `try`/`catch` plus `isNotFoundError`.
- Set `process.exitCode` rather than calling `process.exit()`; the runtime prints
  a termination notice for the latter even when the status is correct.

## Verify before submitting

```sh
cargo fmt --all -- --check
cargo clippy --workspace --exclude neotales-ospm-e2e --exclude neotales-ospm-linux-shims --all-targets --all-features --locked -- -D warnings
cargo clippy --workspace --exclude neotales-ospm-e2e --exclude neotales-ospm-linux-shims --all-targets --no-default-features --locked -- -D warnings
cargo clippy -p neotales-ospm-e2e --all-targets --locked -- -D warnings
cargo clippy -p neotales-ospm-linux-shims --all-targets --no-default-features --features pacman,rpm,flatpak --locked -- -D warnings
cargo test --workspace --exclude neotales-ospm-e2e --exclude neotales-ospm-linux-shims --all-targets --all-features --locked
cargo test --workspace --exclude neotales-ospm-e2e --exclude neotales-ospm-linux-shims --all-targets --no-default-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude neotales-ospm-e2e --exclude neotales-ospm-linux-shims --all-features --no-deps --locked
RUSTDOCFLAGS="-D warnings" cargo doc -p neotales-ospm-linux-shims --no-default-features --features pacman,rpm,flatpak --no-deps --locked
cargo deny --locked check
cargo audit --deny yanked
cargo metadata --no-deps --format-version 1 > metadata.json
vjs .github/scripts/check-msrv.vts
TAG=v0.1.0 vjs .github/scripts/check-release-tag.vts
vjs .github/scripts/package-order.vts
vjs .github/scripts/check-action-pins.vts
```

`cargo audit` reads no config file, so any advisory ignore must be repeated in
`deny.toml` with a reason and a delete condition. There are no ignores today;
never add one to make a red build green.

CI also runs a `features` job that checks each crate's default and empty
feature set, every archive subset, every facade domain, and each Linux shim
feature on its own. The e2e container suite is opt-in via `NEOTALES_OSPM_E2E=1`
and is never enabled on pull requests; host-runner checks use
`NEOTALES_OSPM_HOST_E2E=1`. Both checks require the exact value `1`.

## Branches and releases

- `dev` is the default branch. CI runs on every branch, not only `dev`.
- A release is triggered only by pushing a `v*` tag whose version matches every
  publishable crate, and only when every internal sibling requirement is exact.
  `workflow_dispatch` is a dry run: it checks and packages, and never publishes.
- The publish job runs only for a tag push and only after the check, version, and
  tagged-audit jobs pass. It verifies the crates.io sparse-index `cksum` of any
  already-present version against the local `.crate` artifact. Do not republish
  a version or move a tag once any crate of that version has been uploaded. See
  `RELEASE.md`.
- The first version of a new crate is uploaded manually; later versions publish
  from their tag through crates.io trusted publishing with no GitHub environment.
