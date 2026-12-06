# neotales-ospm-winget

Lightweight MIT-licensed COM/WinRT FFI client for Windows Package Manager
(`Microsoft.Management.Deployment`).

- Uses Windows `ole32.dll` / `combase.dll` dynamic loading (`libloading` on Windows only)
  with no large WinRT binding crate dependency.
- Returns `WingetComError::UnsupportedPlatform` on non-Windows targets.
- For CLI operations (`winget.exe`), see `neotales-ospm-winget-cli`.
