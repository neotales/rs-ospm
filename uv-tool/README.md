# neotales-ospm-uv-tool

Explicit process backend for installing, updating, listing, and uninstalling isolated Python CLI tools via `uv tool`.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_uv_tool::UvTool;

let uv = UvTool::new();
uv.install(&PackageName::new("pycowsay")?)?;
uv.install_version(&PackageName::new("ruff")?, "0.8.0")?;
for tool in uv.list_all()? {
    println!("{} {}", tool.name, tool.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
