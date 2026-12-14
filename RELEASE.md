# Releasing

The 8 publishable workspace crates share one lockstep version (`0.1.0` for the
current graduation release) and one release tag (`v<version>`, e.g. `v0.1.0`).
The tag must match every publishable crate version in `Cargo.toml`
(`core`, `linux-shims`, `linux`, `windows`, `unix`, `lang-tools`, `archives`,
`ospm`) and every internal sibling requirement must be exact (`=0.1.0` for this
release), declared once in `[workspace.dependencies]`.

`neotales-ospm-e2e` sets `publish = false` and is never published. Publishable
packages and their dependency order are generated dynamically from
`cargo metadata` by `.github/scripts/package-order.vts` (invoked through
`.github/actions/package-order`) into `packages.tsv`; there is no hardcoded
wave list to edit when a crate is added.

## Tag push and trusted publishing

Releases are driven by pushing a `v*` tag. A manual `workflow_dispatch` is a
dry run: it runs the `check` job only (format, clippy, isolated feature matrix,
tests, doctests, docs, extracted-package preflight, and packaging dry runs) and
never reaches `audit`, `version`, or `publish`.

On a tag push, `.github/workflows/release.yml` runs:

1. **check** — validates the tree and packages every publishable crate without
   uploading.
2. **audit** — audits the tagged `Cargo.lock` with `cargo audit --deny yanked`
   and `cargo deny --locked check` (no advisory ignores today; do not add one
   to make a red build green).
3. **version** — runs `.github/scripts/check-release-tag.vts` using
   `cargo metadata --no-deps --format-version 1`: the tag must equal
   `v<version>` for every publishable package, all publishable crates must
   share that version, and every publishable sibling dependency must be exact
   `=<version>` (for `0.1.0`, `=0.1.0`). Development dependencies are skipped.
4. **publish** — requests a short-lived crates.io token over OIDC through
   `rust-lang/crates-io-auth-action` and publishes the packages from
   `packages.tsv` in dependency order. There is no `CARGO_REGISTRY_TOKEN`
   secret in this repository and no GitHub environment on the publish job:
   the crates.io trusted publisher for this organisation has an empty
   environment, and setting an environment on only one side fails the token
   exchange.

The publish loop skips a version already listed on crates.io only after
verifying the crates.io sparse-index `cksum` against the locally packaged
`.crate` artifact. A checksum mismatch fails the run. Do not republish a
version or move a tag once any crate of that version has been uploaded. The
loop retries rate limits and known sibling-index lag after a workspace sibling
is uploaded earlier in the same run.

## First upload of a new crate

crates.io OIDC trusted publishing cannot create a crate that does not yet exist
on the registry. For the first version of a new crate, upload that crate
manually once in the topological order printed by
`.github/scripts/package-order.vts` (`packages.tsv`), then configure its
trusted publisher on crates.io for repository `neotales/rs-ospm`, workflow
`.github/workflows/release.yml`, and an empty environment. After the crate
exists, subsequent versions publish from their tag through OIDC; a release
re-run verifies the existing version's sparse-index checksum and skips it.

## Release checklist

1. Set the lockstep `version` to `0.1.0` across all 8 publishable `Cargo.toml`
   manifests and the exact `=0.1.0` internal requirements in
   `[workspace.dependencies]`; update `Cargo.lock`.
2. Run the workspace verification commands and `.github/scripts/package-order.vts`
   locally if desired.
3. Commit on `dev` and push the matching `v0.1.0` tag. The tagged commit's
   lockfile, version check, and OIDC publish job are the release record.
