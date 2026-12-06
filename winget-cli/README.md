# neotales-ospm-winget-cli

Explicit process backend for the Windows Package Manager (`winget`), matching exact package IDs (`--exact --id`) with scope and agreement controls.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, PackageName};
use neotales_ospm_winget_cli::{Winget, WingetScope};

let winget = Winget::new()
    .with_scope(Some(WingetScope::User))
    .with_accept_agreements(true)
    .with_disable_interactivity(true);
winget.install(&PackageName::new("BurntSushi.ripgrep.MSVC")?)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
