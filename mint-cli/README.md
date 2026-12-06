# neotales-ospm-mint-cli

Explicit process backend for Swift CLI executables via `mint`.

## Usage

```rust,no_run
use neotales_ospm_mint_cli::{Mint, MintPackage};

let mint = Mint::new();
let pkg = MintPackage::new("realm/SwiftLint")?;
mint.install(&pkg)?;
for installed in mint.list()? {
    println!("{} {}", installed.name, installed.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
