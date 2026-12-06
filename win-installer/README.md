# neotales-ospm-win-installer

Checksum-verified Windows installer runner and portable payload extractor
supporting:

- **MSI** (`.msi`): standard silent install (`msiexec /i ... /qn /norestart`),
  per-user / machine scope, target directory properties, and **administrative
  portable extraction** (`msiexec /a ... /qn TARGETDIR=...`).
- **MSIX / AppX** (`.msix`, `.msixbundle`, `.appx`, `.appxbundle`): PowerShell
  `Add-AppxPackage` planning and safe OPC ZIP portable extraction.
- **NSIS**: `/S` silent mode with validated trailing `/D=<path>`.
- **Inno Setup**: `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` with
  `/CURRENTUSER` / `/ALLUSERS` and `/DIR=...` portable support.
- **Squirrel**: `--silent` install, `Update.exe --uninstall -s`, and `.nupkg`
  portable payload extraction.
- **WiX Burn**: `/install /quiet /norestart`, custom bundle variables, and
  `/uninstall`.

Every remote download enforces HTTPS-only redirects, size limits, and exact
SHA-256 digest verification before execution or extraction. Installer exit
codes (`0`, `3010`, `1641`, `1602`, `1603`, `1618`, Inno `8`/`2`, NSIS `1`/`2`)
are mapped into structured outcomes.
