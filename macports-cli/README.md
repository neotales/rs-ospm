# neotales-ospm-macports-cli

Explicit process backend for macOS `MacPorts` (`port`).

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_macports_cli::MacPorts;

let ports = MacPorts::new();
ports.install(&PackageName::new("ripgrep")?)?;
for pkg in ports.list_all()? {
    println!("{} {}", pkg.name, pkg.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
