# Backend interfaces, FFI shims, licences, and size audit

Licences below describe the upstream project or library, not every dependency. An
LGPL shim isolates dynamic C ABI loading so MIT workspace crates do not statically link
GPL libraries, though distributors must still review obligations of shipping a combined
runtime against GPL system components with counsel.

## OS and application package managers

| Backend | Native interface and limitations | Upstream licence | Architecture & crate size decision |
| --- | --- | --- | --- |
| WinGet | [Microsoft.Management.Deployment COM API](https://github.com/microsoft/winget-cli/blob/master/doc/specs/%23888%20-%20Com%20Api.md); out-of-proc `WindowsPackageManagerServer.exe` requires App Installer registration/identity in some sessions. | [MIT](https://github.com/microsoft/winget-cli/blob/master/LICENSE) | `neotales-ospm-windows` (`winget-native` raw COM/WinRT activation FFI over `ole32.dll`/`combase.dll` + `winget-cli`). |
| APT | `libapt-pkg` C++ API (`apt-pkg-native`). | GPL-2.0-or-later (`apt`) | `neotales-ospm-linux-shims` (`apt-native` LGPL `cdylib`) + `neotales-ospm-linux` (`apt-native` MIT client & `apt-cli`). |
| pacman | `libalpm` C ABI (targeting ABI 16). | GPL-2.0-or-later (`pacman`) | `neotales-ospm-linux-shims` (`pacman` LGPL `cdylib`) + `neotales-ospm-linux` (`pacman-native` MIT client & `pacman-cli`). |
| RPM / DNF / YUM | `librpm` (`librpm.so.10`) exposes read-only C DB API (`rpmtsCreate`, `rpmtsInitIterator`, `rpmdbNextIterator`, `headerGetString`). DNF5 uses C++ `libdnf5` (LGPL, no official C ABI); legacy YUM is Python GPL. | GPL-2.0-or-later / LGPL-2.1-or-later (`rpm`, `dnf`) | `neotales-ospm-linux-shims` (`rpm` LGPL `cdylib`) + `neotales-ospm-linux` (`rpm-native` MIT client + `dnf-cli` & `yum-cli`). |
| Flatpak | `libflatpak` (`libflatpak.so.0`) exposes GLib C API (`flatpak_installation_list_installed_refs`, etc.) pulling GLib/OSTree at runtime. | LGPL-2.1-or-later | `neotales-ospm-linux-shims` (`flatpak` LGPL `cdylib`) + `neotales-ospm-linux` (`flatpak-native` MIT client + `flatpak-cli`). |
| Chocolatey | `chocolatey.lib` is a .NET assembly; hosting CoreCLR for CLI queries adds tens of MBs of runtime weight. | Apache-2.0 (OSS) | `neotales-ospm-windows` (`chocolatey-cli`, zero extra runtime deps). |
| Scoop | PowerShell scripts (`scoop.ps1`), no C ABI. | Unlicense / MIT | `neotales-ospm-windows` (`scoop-cli`, zero extra deps). |
| AUR | AUR RPC v5 HTTP/JSON API (read-only search/info) + `pacman` foreign queries. Installing PKGBUILDs executes arbitrary shell code. | Various (AUR PKGBUILDs) | `neotales-ospm-linux` (`aur`: HTTP read-only + explicit `pacman` CLI; `reqwest`/`serde_json`). |
| Homebrew | Ruby CLI (`brew`); `brew info --json` is metadata-only, no native install C ABI. | BSD-2-Clause | `neotales-ospm-unix` (`brew`). |
| MacPorts | Tcl/C (`macports1.0` private Tcl extension), no stable public C ABI. | BSD-3-Clause | `neotales-ospm-unix` (`macports-cli`). |
| FreeBSD Ports / `pkg` | Source build tree (`make`) plus binary `pkg` queries (`pkg info -ao`); port builds execute upstream port Makefiles. | BSD-2-Clause | `neotales-ospm-unix` (`freebsd-ports`). |
| Windows Installers | `.msi` (`msiexec /i`, `/a`, `/x`), `.msix`/`.appx` (`Add-AppxPackage` & OPC ZIP extract), Inno Setup, NSIS, Squirrel, WiX Burn. | OS / vendor installers | `neotales-ospm-windows` (`installers-local` + `installers-https` / `win-installer`, `#![forbid(unsafe_code)]`). |

## Programming-language tooling

All 17 language-tool backends share CLI integration over `neotales-ospm-core`
using `neotales-exec` (`serde`/`serde_json` are enabled only for `composer`,
`bun`, `pipx`, `pnpm`, and `rv` structured output):

- **Rust (`cargo`)**: `cargo install` / `uninstall` / `install --list` / `search`.
- **Go (`go`)**: `go install <import>@<ver>`.
- **.NET (`dotnet`)**: `dotnet tool` (`--global`, `--tool-path`, `--local`).
- **Node/JavaScript (`npm`, `pnpm`) and runtimes (`bun`, `deno`)**: global package and tool shims over their CLIs.
- **Python (`uv`, `pipx`)**: `uv tool` (PEP 503 name normalization) and `pipx`.
- **Ruby (`gem`, `rv`)**: `gem` CLI and Spinel Cooperative `rv tool` (`rv` 0.7+ JSON / table list).
- **Swift (`mint`)**: `mint` (`owner/repo[@ver]`).
- **PHP (`composer`)**: `composer global` (`vendor/package[:constraint]`).
- **Java (`jbang`)**: `jbang app`.
- **Elixir (`mix`)**: `mix escript`.
- **Haskell (`cabal`)**: `cabal install` / `update` / `list`.
- **Lua (`luarocks`)**: `luarocks` (global or `--local`).

The `js` preset expands to `bun`, `deno`, `npm`, and `pnpm`; the `ruby` preset
expands to `gem` and `rv`.

See [bundling and crate sizes](bundling-and-size.md) for feature-gated bundle crates
and dead-code stripping guidance.
