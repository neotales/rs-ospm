# neotales-ospm-aur

Arch User Repository (`AUR`) RPC v5 query/info backend paired with `pacman -Qm` foreign-package listing and `pacman -R` removal.

## Security Boundary

AUR `PKGBUILD` and `.install` files are unreviewed arbitrary shell scripts. This crate **deliberately does not implement `Install` or `Update`**, and exposes [`Aur::snapshot_url`] so callers can download and audit a `PKGBUILD` explicitly before building.

## Usage

```rust,no_run
use neotales_ospm_aur::Aur;
use neotales_ospm_core::{List, PackageName, QueryOptions, Search};

let aur = Aur::new();
let results = aur.search("ripgrep", &QueryOptions::default())?;
let foreign = aur.list_all()?;
if let Some(info) = aur.info(&PackageName::new("yay-bin")?)? {
    println!("{} {} -> {}", info.name, info.version, aur.snapshot_url(&PackageName::new("yay-bin")?));
}
println!("{} results, {} foreign installed", results.len(), foreign.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
