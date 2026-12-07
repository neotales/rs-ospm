# rs-ospm

Consolidated Rust workspace for operating system package managers, language-tool CLIs,
verified archives, and Windows installers.

## Publishable Crates (8 + `e2e`)

| Crate | Licence | Features & Scope |
| --- | --- | --- |
| [`neotales-ospm-core`](core/) | MIT | Zero-dependency portable capability traits (`Install`, `Remove`, `List`, `Search`, …) & validated `PackageName` |
| [`neotales-ospm-linux`](linux/) | MIT | Feature-gated (`default = []`) Linux CLIs (`apt-cli`, `pacman-cli`, `dnf-cli`, `yum-cli`, `flatpak-cli`, `aur`) + dynamic MIT clients (`apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`) |
| [`neotales-ospm-linux-shims`](linux-shims/) | LGPL-2.1-or-later | Feature-gated (`default = []`) LGPL `cdylib` C ABI shims for `libapt-pkg`, `libalpm`, `librpm`, and `libflatpak` |
| [`neotales-ospm-windows`](windows/) | MIT | Feature-gated (`default = []`) `winget-native` (lightweight COM/WinRT FFI over `ole32`/`combase`), `winget-cli`, `chocolatey-cli`, `scoop-cli`, and `installers-local` / `installers-https` (`win-installer` for MSI, MSIX/AppX, NSIS, Inno Setup, Squirrel, WiX Burn) |
| [`neotales-ospm-unix`](unix/) | MIT | Feature-gated (`default = []`) macOS & BSD backends (`brew`, `macports-cli`, `freebsd-ports`) |
| [`neotales-ospm-lang-tools`](lang-tools/) | MIT | Feature-gated (`default = []`) 16 language-tool CLIs (`bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `pnpm`, `rv`, `uv`, plus `js` & `ruby` presets) |
| [`neotales-ospm-archives`](archives/) | MIT | Feature-gated (`default = []`) `release`, `archive` extraction, `github`, `gitlab`, and `aqua` recipes |
| [`neotales-ospm`](ospm/) | MIT | Top-level facade crate re-exporting all MIT domain crates behind `default = []` feature gates |
| [`neotales-ospm-e2e`](e2e/) | MIT (`publish = false`) | Disposable Docker container E2E suite (`NEOTALES_OSPM_E2E=1`) and Windows/macOS CI runner checks (`NEOTALES_OSPM_HOST_E2E=1`) |

> All CLI backends execute external programs directly via `neotales-exec` (never through a shell), supporting logging hooks and bounded/isolated execution, and accept caller-supplied flags via `ActionOptions` / `QueryOptions`.

See [backend research](docs/backend-research.md) for native FFI, LGPL isolation, and
licensing notes, and [bundling and crate sizes](docs/bundling-and-size.md) for feature
gates and binary weight tiers.
