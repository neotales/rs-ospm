# Provider priorities

Implement and validate these providers in order, with API-based access where a
supported API exists and an explicit CLI backend where it does not:

1. Aqua registry definitions — implemented in `neotales-ospm-archives` (`aqua`,
   including bounded YAML parsing and recipe planning).
2. GitHub releases — implemented in `neotales-ospm-archives` (`github`, with
   DNS-pinned HTTPS asset download).
3. GitLab releases — implemented in `neotales-ospm-archives` (`gitlab`).
4. WinGet native API — COM/WinRT activation client implemented in
   `neotales-ospm-windows` (`winget-native`); catalog connection, search, and
   mutation remain on the plan, with `winget-cli` available as a CLI backend.
5. Cargo — implemented in `neotales-ospm-lang-tools` (`cargo`).
6. Go — implemented in `neotales-ospm-lang-tools` (`go`).
7. Node tooling — implemented in `neotales-ospm-lang-tools` (`npm`).
8. pnpm — implemented in `neotales-ospm-lang-tools` (`pnpm`).
9. Bun — implemented in `neotales-ospm-lang-tools` (`bun`).
10. Deno — implemented in `neotales-ospm-lang-tools` (`deno`).
11. Homebrew — implemented in `neotales-ospm-unix` (`brew`).

Additional language-tool backends (`cabal`, `composer`, `dotnet`, `gem`,
`jbang`, `luarocks`, `mint`, `mix`, `pipx`, `rv`, `uv`) and OS package managers
are included in their respective workspace crates; see the root README for the
full feature list.

Release providers resolve a release and choose exactly one asset before calling
the archive installer. Explicit asset templates, OS and architecture mappings,
and an exact name or version are supported. Ambiguous assets are rejected rather
than guessed. Archive downloads require an expected SHA-256 from a trusted
source; a checksum downloaded alongside an asset is not an independent trust
source.
