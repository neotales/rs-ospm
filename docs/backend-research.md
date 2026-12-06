# Backend interfaces, FFI shims, licences, and size audit

Licences below describe the upstream project or library, not every dependency. An
LGPL shim isolates dynamic C ABI loading so MIT workspace crates do not statically link
GPL libraries, though distributors must still review obligations of shipping a combined
runtime against GPL system components with counsel.

## OS and application package managers

| Backend | Native interface and limitations | Upstream licence | Architecture & crate size decision |
| --- | --- | --- | --- |
| WinGet | [Microsoft.Management.Deployment COM API](https://github.com/microsoft/winget-cli/blob/master/doc/specs/%23888%20-%20Com%20Api.md); out-of-proc `WindowsPackageManagerServer.exe` requires App Installer registration/identity in some sessions. | [MIT](https://github.com/microsoft/winget-cli/blob/master/LICENSE) | `neotales-ospm-winget` (MIT direct raw COM FFI over `ole32.dll`/`combase.dll`, no `windows` mega-crate) + `neotales-ospm-winget-cli` (MIT explicit CLI). |
| APT | `libapt-pkg` C++ API (`apt-pkg-native`). | GPL-2.0-or-later (`apt`) | `neotales-ospm-apt-shim` (LGPL C ABI `cdylib`) + `neotales-ospm-apt` (MIT `libloading` client) + `neotales-ospm-apt-cli` (MIT CLI). |
| pacman | `libalpm` C ABI (targeting ABI 16). | GPL-2.0-or-later (`pacman`) | `neotales-ospm-pacman-shim` (LGPL C ABI `cdylib` over `libloading`) + `neotales-ospm-pacman` (MIT client) + `neotales-ospm-pacman-cli` (MIT CLI). |
| RPM / DNF / YUM | `librpm` (`librpm.so.10`) exposes read-only C DB API (`rpmtsCreate`, `rpmtsInitIterator`, `rpmdbNextIterator`, `headerGetString`). DNF5 uses C++ `libdnf5` (LGPL, no official C ABI); legacy YUM is Python GPL. | GPL-2.0-or-later / LGPL-2.1-or-later (`rpm`, `dnf`) | `neotales-ospm-rpm-shim` (LGPL C ABI `cdylib` over `libloading`) + `neotales-ospm-rpm` (MIT client) for fast native RPM queries + `dnf-cli` & `yum-cli` (MIT CLI). |
| Flatpak | `libflatpak` (`libflatpak.so.0`) exposes GLib C API (`flatpak_installation_list_installed_refs`, etc.) pulling GLib/OSTree at runtime. | LGPL-2.1-or-later | `neotales-ospm-flatpak-shim` (LGPL C ABI `cdylib` over `libloading`) + `neotales-ospm-flatpak` (MIT client) + `neotales-ospm-flatpak-cli` (MIT CLI). |
| Chocolatey | `chocolatey.lib` is a .NET assembly; hosting CoreCLR for CLI queries adds tens of MBs of runtime weight. | Apache-2.0 (OSS) | CLI-only (`neotales-ospm-chocolatey-cli`, zero runtime deps). |
| Scoop | PowerShell scripts (`scoop.ps1`), no C ABI. | Unlicense / MIT | CLI-only (`neotales-ospm-scoop-cli`, zero extra deps). |
| AUR | AUR RPC v5 HTTP/JSON API (read-only search/info) + `pacman` foreign queries. Installing PKGBUILDs executes arbitrary shell code. | Various (AUR PKGBUILDs) | `neotales-ospm-aur` (HTTP read-only + explicit `pacman` CLI; `reqwest`/`serde_json`). |
| Homebrew | Ruby CLI (`brew`); `brew info --json` is metadata-only, no native install C ABI. | BSD-2-Clause | CLI-only (`neotales-ospm-brew-cli`). |
| MacPorts | Tcl/C (`macports1.0` private Tcl extension), no stable public C ABI. | BSD-3-Clause | CLI-only (`neotales-ospm-macports-cli`). |
| FreeBSD Ports | Makefile build tree (`make` + `pkg info -ao`), executes port scripts. | BSD-2-Clause | CLI-only (`neotales-ospm-freebsd-ports-cli`). |
| Windows Installers | `.msi` (`msiexec /i`, `/a`, `/x`), `.msix`/`.appx` (`Add-AppxPackage` & OPC ZIP extract), Inno Setup, NSIS, Squirrel, WiX Burn. | OS / vendor installers | `neotales-ospm-win-installer` (MIT, `#![forbid(unsafe_code)]`, reuses `reqwest`/`sha2`/`zip`). |

## Programming-language tooling

All 13 language tool backends share zero-bloat CLI integration over `neotales-ospm-core`
(plus `serde_json` only for structured JSON list/search output in `composer-cli`, `uv-tool`, `rv-tool`):

- **Rust (`cargo-tool`)**: `cargo install` / `uninstall` / `install --list` / `search`.
- **Go (`go-tool`)**: `go install <import>@<ver>`.
- **.NET (`dotnet-tool`)**: `dotnet tool` (`--global`, `--tool-path`, `--local`).
- **Node (`npm` / `pnpm`)**, **Bun (`bun`)**, **Deno (`deno`)**: JavaScript/TypeScript CLIs.
- **Python (`uv-tool`)**: `uv tool` (PEP 503 name normalization).
- **Ruby (`gem-cli` & `rv-tool`)**: `gem` CLI + Spinel Cooperative `rv tool` (`rv` 0.7+ JSON / table list).
- **Swift (`mint-cli`)**: `mint` (`owner/repo[@ver]`).
- **PHP (`composer-cli`)**: `composer global` (`vendor/package[:constraint]`).
- **Java (`jbang-cli`)**: `jbang app`.
- **Elixir (`mix-escript`)**: `mix escript`.
- **Haskell (`cabal-cli`)**: `cabal install` / `update` / `list`.
- **Lua (`luarocks-cli`)**: `luarocks` (global or `--local`).

See [bundling and crate sizes](bundling-and-size.md) for feature-gated bundle crates
and dead-code stripping guidance.
