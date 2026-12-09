# Releasing

The 8 publishable workspace crates share a single version. The `v*` git tag must
match the literal version in every `Cargo.toml` (`core`, `linux-shims`, `linux`,
`windows`, `unix`, `lang-tools`, `archives`, `ospm`).

## Initial release (`0.0.0-alpha.0`)

crates.io OIDC trusted publishing cannot create a crate that does not yet exist
on the registry. Publish `0.0.0-alpha.0` manually first using
`/home/dev/work/rs/publish.sh` in topological dependency order:

1. **Wave 1:** `neotales-ospm-core`
2. **Wave 2:** `neotales-ospm-linux-shims` (LGPL-2.1-or-later),
   `neotales-ospm-linux`, `neotales-ospm-windows`, `neotales-ospm-unix`,
   `neotales-ospm-lang-tools`, `neotales-ospm-archives`
3. **Wave 3:** `neotales-ospm` (unified MIT facade)

After all 8 crates exist on crates.io, configure OIDC trusted publishing for each
crate pointing to repository `neotales/rs-ospm` and workflow
`.github/workflows/release.yml` (do not store registry tokens in this repository).

## Subsequent releases (`v*` tags)

Publishing for subsequent versions runs through `.github/workflows/release.yml`
via OIDC:

1. Bump `version` across all 8 publishable `Cargo.toml` manifests and their
   internal workspace dependency specs (`core`, `archives`, `lang-tools`,
   `linux`, `unix`, `windows`, and `e2e` dev-dependencies).
2. Refresh `Cargo.lock` and verify workspace checks pass.
3. Commit on `dev` and push the matching `v<version>` tag.

`neotales-ospm-e2e` sets `publish = false` and is never published.
