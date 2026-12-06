# neotales-ospm-composer-cli

Explicit process backend for global PHP CLI tools via `composer global`.

## Usage

```rust,no_run
use neotales_ospm_composer_cli::{Composer, ComposerPackage};

let composer = Composer::new();
let pkg = ComposerPackage::new("psy/psysh")?;
composer.install(&pkg)?;
for installed in composer.list()? {
    println!("{} {}", installed.name, installed.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
