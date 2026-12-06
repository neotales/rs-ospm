# neotales-ospm-windows

Feature-gated MIT Windows package management and installer orchestration:

- `winget-native`: lightweight COM/WinRT FFI over `ole32.dll` and `combase.dll`
- `winget-cli`, `chocolatey-cli`, `scoop-cli`: explicit process backends
- `installers-local` / `installers-https` (`win-installer`): verified MSI (incl. `/a`
  admin portable extraction), MSIX/AppX OPC ZIP, NSIS, Inno Setup, Squirrel, and WiX Burn
