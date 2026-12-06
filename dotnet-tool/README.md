# neotales-ospm-dotnet-tool

Explicit process backend for installing, updating, removing, listing, and searching `.NET` CLI tools via `dotnet tool`.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName, QueryOptions, Search};
use neotales_ospm_dotnet_tool::{DotnetTool, DotnetToolScope};

let dotnet = DotnetTool::new().with_scope(DotnetToolScope::Global);
dotnet.install(&PackageName::new("dotnetsay")?)?;
dotnet.install_version(&PackageName::new("dotnetsay")?, "2.1.7")?;

for tool in dotnet.list_all()? {
    println!("{} {}", tool.name, tool.version);
}

let mut opts = QueryOptions::default();
opts.extra.insert("take".into(), Box::new(20u32));
let hits = dotnet.search("format", &opts)?;
println!("{} matches", hits.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Notes

- Supports [`DotnetToolScope::Global`] (`--global`), [`DotnetToolScope::ToolPath`] (`--tool-path <dir>`), and [`DotnetToolScope::Local`] (`--local`).
- Project NuGet package dependencies (`dotnet add package`) are intentionally separate and out of scope.

## Licence

[MIT](LICENSE.md)
