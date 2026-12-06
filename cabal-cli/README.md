# neotales-ospm-cabal-cli

Explicit process backend for Haskell CLI executables via `cabal`.

## Usage

```rust,no_run
use neotales_ospm_cabal_cli::Cabal;
use neotales_ospm_core::{Install, PackageName, QueryOptions, Search, UpdateSources};

let cabal = Cabal::new().with_overwrite_always(true);
cabal.update_sources()?;
cabal.install(&PackageName::new("hello")?)?;
let hits = cabal.search("hello", &QueryOptions::default())?;
println!("{} matches", hits.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
