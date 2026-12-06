# neotales-ospm-dnf-cli

Explicit process backend for Fedora and Enterprise Linux `dnf`.

## Usage

```rust,no_run
use neotales_ospm_core::{Install, List, PackageName};
use neotales_ospm_dnf_cli::Dnf;

let dnf = Dnf::new().with_assume_yes(true);
dnf.install(&PackageName::new("ripgrep")?)?;
let installed = dnf.list_all()?;
println!("{} packages installed", installed.len());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Notes

- Invokes `dnf` directly without a shell or `sudo`.
- Passes `--` before package names and validated search queries.
- `List` and `Search` run with `LC_ALL=C` and reject unknown `QueryOptions::extra` keys.

## Licence

[MIT](LICENSE.md)
