# neotales-ospm-scoop-cli

Explicit process backend for Windows `scoop` with user/global scope control and `cmd.exe` metacharacter query guards.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, PackageName};
use neotales_ospm_scoop_cli::{Scoop, ScoopScope};

let scoop = Scoop::new().with_scope(ScoopScope::User);
scoop.install(&PackageName::new("ripgrep")?)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
