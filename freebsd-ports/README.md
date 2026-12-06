# neotales-ospm-freebsd-ports-cli

Explicit process backend for the source-based **FreeBSD Ports** framework (`make -C /usr/ports/<category>/<port>`) and `pkg info -ao` origin queries.

## Usage

```rust,no_run
use neotales_ospm_freebsd_ports_cli::{FreeBsdPorts, PortOrigin};

let ports = FreeBsdPorts::new().with_batch(true);
let ripgrep = PortOrigin::new("sysutils/ripgrep")?;
ports.install(&ripgrep)?;
let found = ports.search("ripgrep")?;
println!("{} matches", found.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Notes

- Uses [`PortOrigin`] (`<category>/<port>`) because `/` is rejected by portable `PackageName`.
- Building a port from source executes upstream port Makefiles and upstream build scripts; enable `with_batch(true)` only when default port options are acceptable.

## Licence

[MIT](LICENSE.md)
