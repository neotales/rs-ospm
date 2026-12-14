# Native WinGet backend

`neotales-ospm-windows` ships a lightweight COM/WinRT **activation client** behind
the `winget-native` feature (`windows/src/winget.rs`). It currently connects to
`Microsoft.Management.Deployment.PackageManager` and exposes activation-level
inspection only; catalog queries and package mutations are not implemented yet.
The separate `winget-cli` backend drives the `winget` command when a CLI path is
acceptable.

## Existing implementation

- Loads `ole32.dll` and `combase.dll` with `LOAD_LIBRARY_SEARCH_SYSTEM32` via
  `libloading` (`0.9`, Windows-only), avoiding the full `windows` metadata crate.
- Initialises COM as multi-threaded (`CoInitializeEx`), tolerates
  `RPC_E_CHANGED_MODE` without uninitialising another owner's apartment, and
  releases/uninitialises on drop.
- Activates the production or preview `PackageManager` CLSID (or an explicit
  CLSID) out-of-process with `CLSCTX_LOCAL_SERVER` and `IInspectable`.
- Reads `IInspectable::GetRuntimeClassName` and `GetIids` through a minimal
  vtable, freeing WinRT and COM strings/memory with `WindowsDeleteString` and
  `CoTaskMemFree`.
- Classifies `REGDB_E_CLASSNOTREG` (App Installer not registered), `E_ACCESSDENIED`
  (package identity/DCOM restriction), and other HRESULTs through
  `WingetComError`; non-Windows hosts return `WingetComError::UnsupportedPlatform`.

## Planned catalog and mutation work

The following remains a design and verification plan, not shipped functionality:

1. For installed packages, connect to the predefined local installed catalog;
   for search, connect to explicitly selected configured catalogs. Map package
   IDs and installed or default-install versions to the core types, retaining
   source identity in metadata. Check connection and search statuses as well as
   HRESULTs; treat truncated results as incomplete, not as a complete list.
   Define empty-query, version-filter, and unsupported-option behavior explicitly.
2. Resolve exact IDs and source ambiguity before any mutation. Add install,
   update, or removal only after validating their current IDL contracts, completion
   statuses, cancellation, privilege and interaction behavior. Do not silently
   choose among ambiguous matches or elevate privileges.

## Packaging and activation risks

- App Installer must be present and registered for the relevant user; its
  availability and API contract version vary by machine. An installed Rust
  binary alone does not ensure the COM server is available.
- Choose and document out-of-process versus in-process deployment deliberately.
  In-process deployment may require architecture-specific native binaries,
  manifests, and dependency redistribution; verify their licensing and servicing.
  Do not bundle or load an unverified binary from an untrusted location.
- COM apartment/thread affinity, elevated activation, architecture, package
  identity, policy, and asynchronous completion can affect behavior. Validate
  each supported configuration rather than assuming the ordinary-user path
  covers all of them.

## Verification gates

- Run formatting, linting, and tests on supported targets; a Linux build or
  Windows cross-compilation is not a Windows runtime test. Offline tests cover
  GUID layout, provider id, and HRESULT classification.
- On Windows with a known App Installer version, exercise real COM activation,
  catalog connection, an exact-ID search, installed-package enumeration and
  version mapping. Test missing registration, failed catalog connection, no
  matches, ambiguous IDs, unsupported options and truncated results. Record
  OS, architecture, App Installer version, privileges, and command outcomes.
- Test elevated activation separately if it is supported; otherwise return a
  documented error. Test unsupported versions and non-Windows behavior.
- Run install/update/removal tests only with explicit authorization in a
  disposable Windows environment, using a controlled package and checking
  postconditions and cleanup. Avoid relying on public catalog availability for
  deterministic tests.
- The existing Windows CI runs workspace members; enabling additional native
  tests requires them to stay opt-in and clearly reported. Do not treat an
  unexecuted CI plan as verification.

## Primary sources

- [WinGet COM API specification and examples](https://github.com/microsoft/winget-cli/blob/master/doc/specs/%23888%20-%20Com%20Api.md)
  — initial contract and out-of-process activation design; check the current
  IDL for subsequent changes.
- [Current WinGet deployment IDL](https://github.com/microsoft/winget-cli/blob/master/src/Microsoft.Management.Deployment/PackageManager.idl)
  and [Microsoft's activation factory](https://github.com/microsoft/winget-cli/blob/master/src/PowerShell/Microsoft.WinGet.Client.Engine/Helpers/ManagementDeploymentFactory.cs).
- [Microsoft `windows-bindgen` guidance](https://github.com/microsoft/windows-rs/blob/master/docs/crates/windows-bindgen.md)
  — generation from Windows metadata and committed bindings for future typed projections.
- [Microsoft WinGet installation documentation](https://learn.microsoft.com/en-us/windows/package-manager/winget/)
  — App Installer distribution and supported environments.
