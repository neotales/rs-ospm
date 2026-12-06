# neotales-ospm-jbang-cli

Explicit process backend for JVM CLI applications via `jbang app`.

## Usage

```rust,no_run
use neotales_ospm_core::PackageName;
use neotales_ospm_jbang_cli::{Jbang, JbangAppRef};

let jbang = Jbang::new().with_force(true);
let app = JbangAppRef::new("hello@jbangdev")?;
jbang.install(&app, Some(&PackageName::new("hello")?))?;
for installed in jbang.list()? {
    println!("{}", installed.name);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
