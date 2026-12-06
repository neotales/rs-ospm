# neotales-ospm-lang-tools

Feature-gated MIT crate consolidating 14 programming-language CLI tool installers:
`bun`, `cabal`, `cargo`, `composer`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`,
`mint`, `mix`, `pnpm`, `rv`, and `uv`.

All backends default to disabled (`default = []`) so callers only compile what they enable.
