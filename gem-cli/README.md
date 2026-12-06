# neotales-ospm-gem-cli

Explicit process backend for Ruby `gem` package and executable installation.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_gem_cli::Gem;

let gem = Gem::new().with_user_install(true);
gem.install(&PackageName::new("rubocop")?)?;
for pkg in gem.list_all()? {
    println!("{} {}", pkg.name, pkg.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
