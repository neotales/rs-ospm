# neotales-ospm-chocolatey-cli

Explicit process backend for Chocolatey v2+ (`choco list -r` without deprecated `--local-only`).

## Usage

```rust,no_run
use neotales_ospm_chocolatey_cli::Chocolatey;
use neotales_ospm_core::{Install, PackageName};

let choco = Chocolatey::new().with_assume_yes(true);
choco.install(&PackageName::new("ripgrep")?)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
