# Releasing

The 8 publishable workspace crates share a single version. The `v*` git tag must
match the literal version in every `Cargo.toml` (`core`, `linux-shims`, `linux`,
`windows`, `unix`, `lang-tools`, `archives`, `ospm`).

Publishing runs in three dependency waves via OIDC (`release.yml`):

1. **Wave 1:** `neotales-ospm-core`
2. **Wave 2:** `neotales-ospm-linux-shims` (LGPL-2.1-or-later), `neotales-ospm-linux`,
   `neotales-ospm-windows`, `neotales-ospm-unix`, `neotales-ospm-lang-tools`,
   `neotales-ospm-archives`
3. **Wave 3:** `neotales-ospm` (unified MIT facade)

Configure OIDC trusted publishing on crates.io for those 8 crates pointing to
`neotales/rs-ospm` and `.github/workflows/release.yml` (do not store registry
tokens in the repository). `neotales-ospm-e2e` has `publish = false` and is
never published.

For a new release, bump the version across the 8 manifests and their internal
`core` / bundle dependency specs, update `Cargo.lock`, verify full workspace
checks pass, commit to `dev`, and push the matching `v<version>` tag.
