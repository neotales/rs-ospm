# neotales-ospm-mix-escript

Explicit process backend for Elixir CLI escripts via `mix escript`.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_mix_escript::MixEscript;

let mix = MixEscript::new().with_force(true);
mix.install(&PackageName::new("earmark")?)?;
for app in mix.list_all()? {
    println!("{}", app.name);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
