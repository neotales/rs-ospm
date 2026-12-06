# neotales-ospm-flatpak-cli

Explicit process backend for `flatpak` with `--user` / `--system` scope control and reverse-DNS application ID validation.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, PackageName};
use neotales_ospm_flatpak_cli::{Flatpak, FlatpakScope};

let flatpak = Flatpak::new()
    .with_scope(FlatpakScope::User)
    .with_noninteractive(true);
flatpak.install(&PackageName::new("org.mozilla.firefox")?)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
