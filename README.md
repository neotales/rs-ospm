# rs-ospm

Consolidated Rust workspace for operating system package managers, language-tool CLIs,
verified archives, and Windows installers.

By [x0craft](https://github.com/x0craft).

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/neotales/rs-ospm)

[![crates.io](https://img.shields.io/crates/v/neotales-ospm.svg)](https://crates.io/crates/neotales-ospm)
[![docs.rs](https://docs.rs/neotales-ospm/badge.svg)](https://docs.rs/neotales-ospm)
[![CI](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/neotales/rs-ospm/actions/workflows/ci.yml)

## Install

Add the facade with the coarse domain modules you need:

```sh
cargo add neotales-ospm --features archives,lang-tools
```

Or depend directly on individual crates for fine-grained feature selection:

```sh
cargo add neotales-ospm-archives --features archive
cargo add neotales-ospm-lang-tools --features cargo,uv
cargo add neotales-ospm-linux --features apt-cli,pacman-cli
cargo add neotales-ospm-unix --features brew,freebsd-ports
cargo add neotales-ospm-windows --features winget-cli,installers-local
```

## Publishable crates (8 + `e2e`)

| Crate | Licence | Features and scope |
| --- | --- | --- |
| [`neotales-ospm-core`](core/) | MIT | Zero-dependency portable capability traits (`Install`, `Remove`, `List`, `Search`, …), validated `PackageName`, shared stderr sanitization, and IANA non-global IP/localhost checks |
| [`neotales-ospm-linux`](linux/) | MIT | Feature-gated (`default = []`) Linux CLIs (`apk-cli`, `apt-cli`, `pacman-cli`, `dnf-cli`, `yum-cli`, `zypper-cli`, `flatpak-cli`, `aur`) and dynamic MIT clients (`apt-native`, `pacman-native`, `rpm-native`, `flatpak-native`) |
| [`neotales-ospm-linux-shims`](linux-shims/) | LGPL-2.1-or-later | Feature-gated (`default = []`) LGPL `cdylib` C ABI shims for `libapt-pkg`, `libalpm`, `librpm`, and `libflatpak` |
| [`neotales-ospm-windows`](windows/) | MIT | Feature-gated (`default = []`) `winget-native` (lightweight COM/WinRT FFI over `ole32`/`combase`), `winget-cli`, `chocolatey-cli`, `scoop-cli`, and `installers-local` / `installers-https` (`win-installer` for MSI, MSIX/AppX, NSIS, Inno Setup, Squirrel, WiX Burn) |
| [`neotales-ospm-unix`](unix/) | MIT | Feature-gated (`default = []`) macOS and BSD backends (`brew`, `macports-cli`, `freebsd-pkg` for the FreeBSD binary `pkg` lifecycle, `freebsd-ports` for FreeBSD Ports `make` plus binary `pkg info -ao` queries, `pkgin`) |
| [`neotales-ospm-lang-tools`](lang-tools/) | MIT | Feature-gated (`default = []`) 17 language-tool CLIs (`bun`, `cabal`, `cargo`, `composer`, `deno`, `dotnet`, `gem`, `go`, `jbang`, `luarocks`, `mint`, `mix`, `npm`, `pipx`, `pnpm`, `rv`, `uv`, plus `js` and `ruby` presets) |
| [`neotales-ospm-archives`](archives/) | MIT | Feature-gated (`default = []`) `release`, verified `archive` extraction and raw HTTPS binary installation (`install_https_binary` / `HttpsArchiveRecipe`), `github`, `gitlab`, and `aqua` recipes |
| [`neotales-ospm`](ospm/) | MIT | Top-level facade crate re-exporting all MIT domain crates behind coarse `default = []` feature gates |
| [`neotales-ospm-e2e`](e2e/) | MIT (`publish = false`) | Disposable Docker container E2E suite (`NEOTALES_OSPM_E2E=1`) and Windows/macOS CI runner checks (`NEOTALES_OSPM_HOST_E2E=1`) |

> All CLI backends use structured process invocation through `neotales-exec` with no
> string-built shell command lines, bounded capture, timeouts, flag/query checks, and
> explicit opt-in privilege/consent behaviour. Documented interpreter exceptions are
> narrow and platform-required: Windows `.cmd` batch shims (such as `npm.cmd`) are
> started by the platform command interpreter with metacharacter restrictions, and
> MSIX/AppX installation invokes `powershell.exe` directly for `Add-AppxPackage`.

See [backend research](https://github.com/neotales/rs-ospm/blob/dev/docs/backend-research.md)
for native FFI, LGPL isolation, and licensing notes, and
[bundling and crate sizes](https://github.com/neotales/rs-ospm/blob/dev/docs/bundling-and-size.md)
for feature gates and binary weight tiers.
