# neotales-ospm-rv-tool

Explicit process backend for Spinel Cooperative's `rv` Ruby tool installer (`rv tool`).

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_rv_tool::RvTool;

let rv = RvTool::new();
rv.install(&PackageName::new("rubocop")?)?;
rv.install_version(&PackageName::new("rubocop")?, "1.70.0")?;
for tool in rv.list_all()? {
    println!("{} {}", tool.name, tool.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
