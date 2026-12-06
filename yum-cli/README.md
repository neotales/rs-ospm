# neotales-ospm-yum-cli

Explicit process backend for `yum` package management (distinct from DNF: uses `yum update` and `yum list installed`).

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_yum_cli::Yum;

let yum = Yum::new().with_assume_yes(true);
yum.install(&PackageName::new("curl")?)?;
let installed = yum.list_all()?;
println!("{} packages installed", installed.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
