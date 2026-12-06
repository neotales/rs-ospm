# neotales-ospm-luarocks-cli

Explicit process backend for LuaRocks (`luarocks`), supporting `--local` trees and `--porcelain` parsing.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_luarocks_cli::LuaRocks;

let rocks = LuaRocks::new().with_local(true);
rocks.install(&PackageName::new("busted")?)?;
for rock in rocks.list_all()? {
    println!("{} {}", rock.name, rock.version);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Licence

[MIT](LICENSE.md)
