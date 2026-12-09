# rs-ospm

Consolidated Rust workspace for operating system package managers, language-tool CLIs,
verified archives, and Windows installers.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

## Publishable crates (8 + `e2e`)

| Crate | Licence | Features and scope |
| --- | --- | --- |
| [`neotales-ospm-core`](core/) | MIT | Zero-dependency portable capability traits (`Install`, `Remove`, `List`, `Search`, …) and validated `PackageName` |
| [`neotales-ospm-linux`](linux/) | MIT | Feature-gated (`default = []`) Linux CLIs (`apk-cli`, `apt-cli`, `pacman-cli`, `dnf-cli`, `yum-cli`, `zypper-cli`, `flatpak-cli`, `aur`) and dynamic MIT clients (`apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`) |
| [`neotales-ospm-linux-shims`](linux-shims/) | LGPL-2.1-or-later | Feature-gated (`default = []`) LGPL `cdylib` C ABI shims for `libapt-pkg`, `libalpm`, `librpm`, and `libflatpak` |
| [`neotales-ospm-windows`](windows/) | MIT | Feature-gated (`default = []`) `winget-native` (lightweight COM/WinRT FFI over `ole32`/`combase`), `winget-cli`, `chocolatey-cli`, `scoop-cli`, and `installers-local` / `installers-https` (`win-installer` for MSI, MSIX/AppX, NSIS, Inno Setup, Squirrel, WiX Burn) |
| [`neotales-ospm-unix`](unix/) | MIT | Feature-gated (`default = []`) macOS and BSD backends (`brew`, `macports-cli`, `freebsd-ports`, `pkgin`) |
| [`neotales-ospm-lang-tools`](lang-tools/) | MIT | Feature-gated (`default = []`) 17 language-tool CLIs (`bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `pipx`, `pnpm`, `rv`, `uv`, plus `js` and `ruby` presets) |
| [`neotales-ospm-archives`](archives/) | MIT | Feature-gated (`default = []`) `release`, verified `archive` extraction, `github`, `gitlab`, and `aqua` recipes |
| [`neotales-ospm`](ospm/) | MIT | Top-level facade crate re-exporting all MIT domain crates behind `default = []` feature gates |
| [`neotales-ospm-e2e`](e2e/) | MIT (`publish = false`) | Disposable Docker container E2E suite (`NEOTALES_OSPM_E2E=1`) and Windows/macOS CI runner checks (`NEOTALES_OSPM_HOST_E2E=1`) |

> All CLI backends execute external programs directly via `neotales-exec` (never through a shell), with bounded capture, timeouts, flag/query checks, and explicit opt-in privilege/consent behaviour.

See [backend research](docs/backend-research.md) for native FFI, LGPL isolation, and
licensing notes, and [bundling and crate sizes](docs/bundling-and-size.md) for feature
gates and binary weight tiers.
