//! Checksum-verified Windows installer runner and portable payload extractor.
use std::collections::{BTreeMap, HashSet};
use std::error::Error as StdError;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
#[cfg(feature = "installers-https")]
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
#[cfg(feature = "installers-https")]
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use neotales_exec::{Command, Output};
use neotales_ospm_core::sanitize_stderr;
#[cfg(feature = "installers-https")]
use neotales_ospm_core::{is_localhost_hostname, is_non_global_ip};

use reqwest::StatusCode;
#[cfg(feature = "installers-https")]
use reqwest::blocking::Client;
#[cfg(feature = "installers-https")]
use reqwest::redirect::Policy;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zip::ZipArchive;

use crate::MAX_CLI_OUTPUT_BYTES;

/// Default maximum compressed installer download size (512 MiB).
pub const DEFAULT_DOWNLOAD_LIMIT: u64 = 512 * 1024 * 1024;
/// Default maximum total decompressed ZIP extraction size for portable MSIX/Squirrel (1 GiB).
pub const DEFAULT_EXTRACT_LIMIT: u64 = 1024 * 1024 * 1024;
const MAX_PORTABLE_ZIP_ENTRIES: usize = 65_536;
const DEFAULT_INSTALLER_TIMEOUT: Duration = Duration::from_secs(900);
#[cfg(feature = "installers-https")]
const MAX_REDIRECTS: usize = 10;

/// Supported Windows installer package and bootstrapper formats.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum InstallerKind {
    /// Windows Installer database (`.msi`).
    Msi,
    /// MSIX package or bundle (`.msix`, `.msixbundle`).
    Msix,
    /// AppX package or bundle (`.appx`, `.appxbundle`).
    Appx,
    /// Nullsoft Scriptable Install System (`.exe`).
    Nsis,
    /// Inno Setup installer (`.exe`).
    InnoSetup,
    /// Squirrel.Windows installer or `.nupkg` package.
    Squirrel,
    /// WiX Toolset Burn bootstrapper bundle (`.exe`).
    WixBurn,
    /// Generic executable installer with explicit caller silent arguments.
    CustomExe,
}

/// Detects unambiguous installer formats by file extension.
///
/// `.exe` installers are intentionally ambiguous between NSIS, Inno Setup, Squirrel, and
/// WiX Burn, so callers must specify the [`InstallerKind`] explicitly for `.exe` files.
pub fn detect_kind_from_path(path: &Path) -> Option<InstallerKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "msi" => Some(InstallerKind::Msi),
        "msix" | "msixbundle" => Some(InstallerKind::Msix),
        "appx" | "appxbundle" => Some(InstallerKind::Appx),
        "nupkg" => Some(InstallerKind::Squirrel),
        _ => None,
    }
}

/// Desired installation privilege/user scope.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InstallScope {
    /// Let the installer decide its authored default scope.
    #[default]
    Default,
    /// Per-user installation (no elevation where supported).
    User,
    /// Machine-wide / administrative scope.
    Machine,
}

/// Configuration required when running in [`InstallMode::Portable`].
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortableConfig {
    /// Destination directory where portable files should be unpacked or installed.
    pub target_dir: PathBuf,
    /// Permits direct OPC/NuGet ZIP extraction for `.msix`, `.appx`, or Squirrel `.nupkg`.
    pub allow_archive_extraction: bool,
    /// Retains a copy of the downloaded installer inside `target_dir` when unpacking fails/not needed.
    pub keep_installer_copy: bool,
    /// Optional explicit external unpacker executable (e.g. `lessmsi`, custom helper).
    pub external_unpacker: Option<PathBuf>,
    /// Extra arguments appended when running the installer/unpacker.
    pub extra_args: Vec<String>,
}

impl PortableConfig {
    /// Creates a [`PortableConfig`] targeting `target_dir` with safe defaults.
    pub fn new(target_dir: impl Into<PathBuf>) -> Self {
        Self {
            target_dir: target_dir.into(),
            allow_archive_extraction: true,
            keep_installer_copy: false,
            external_unpacker: None,
            extra_args: Vec::new(),
        }
    }

    /// Sets [`Self::allow_archive_extraction`].
    pub fn with_allow_archive_extraction(mut self, allow: bool) -> Self {
        self.allow_archive_extraction = allow;
        self
    }

    /// Sets [`Self::keep_installer_copy`].
    pub fn with_keep_installer_copy(mut self, keep: bool) -> Self {
        self.keep_installer_copy = keep;
        self
    }

    /// Sets [`Self::external_unpacker`].
    pub fn with_external_unpacker(mut self, unpacker: impl Into<PathBuf>) -> Self {
        self.external_unpacker = Some(unpacker.into());
        self
    }

    /// Sets [`Self::extra_args`].
    pub fn with_extra_args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.extra_args = args.into_iter().map(Into::into).collect();
        self
    }
}

/// Standard system/user install vs isolated portable installation/extraction.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum InstallMode {
    /// Normal silent install using the installer's native database/registration flow.
    #[default]
    Standard,
    /// Isolated portable install (e.g. MSI `/a` administrative install, Inno `/DIR`, OPC ZIP extract).
    Portable(PortableConfig),
}

/// Request parameters controlling silent install, target directories, exit codes, and tooling.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct InstallRequest {
    /// Format of the installer artifact.
    pub kind: InstallerKind,
    /// Standard vs portable mode.
    pub mode: InstallMode,
    /// User vs machine installation scope.
    pub scope: InstallScope,
    /// Custom installation directory override (when supported by `kind`).
    pub target_dir: Option<PathBuf>,
    /// MSI / WiX Burn property name for [`Self::target_dir`] (defaults to `TARGETDIR` / `InstallFolder`).
    pub target_dir_property: Option<String>,
    /// Optional log output path.
    pub log_file: Option<PathBuf>,
    /// Additional installer `PROPERTY=VALUE` definitions (MSI / WiX Burn).
    pub properties: BTreeMap<String, String>,
    /// Silent arguments for [`InstallerKind::CustomExe`] (or overrides).
    pub silent_args: Vec<String>,
    /// Caller-supplied exit codes treated as [`ExitOutcome::Success`].
    pub extra_success_codes: Vec<i32>,
    /// Caller-supplied exit codes treated as [`ExitOutcome::RebootRequired`].
    pub extra_reboot_codes: Vec<i32>,
    /// Passes `-AllowUnsigned` to `Add-AppxPackage` for MSIX/AppX when true.
    pub allow_unsigned_appx: bool,
    /// Explicit override path for `msiexec` (used in tests or custom hosts).
    pub msiexec_executable: Option<PathBuf>,
    /// Explicit override path for PowerShell (`pwsh` / `powershell`).
    pub powershell_executable: Option<PathBuf>,
    /// Maximum compressed installer download bytes.
    pub max_download_bytes: u64,
    /// Maximum extracted ZIP payload bytes in portable mode.
    pub max_extract_bytes: u64,
}

impl InstallRequest {
    /// Creates an [`InstallRequest`] with safe defaults for `kind`.
    pub fn new(kind: InstallerKind) -> Self {
        Self {
            kind,
            mode: InstallMode::Standard,
            scope: InstallScope::Default,
            target_dir: None,
            target_dir_property: None,
            log_file: None,
            properties: BTreeMap::new(),
            silent_args: Vec::new(),
            extra_success_codes: Vec::new(),
            extra_reboot_codes: Vec::new(),
            allow_unsigned_appx: false,
            msiexec_executable: None,
            powershell_executable: None,
            max_download_bytes: DEFAULT_DOWNLOAD_LIMIT,
            max_extract_bytes: DEFAULT_EXTRACT_LIMIT,
        }
    }

    /// Sets [`InstallMode`].
    pub fn with_mode(mut self, mode: InstallMode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets [`InstallScope`].
    pub fn with_scope(mut self, scope: InstallScope) -> Self {
        self.scope = scope;
        self
    }

    /// Sets [`Self::target_dir`].
    pub fn with_target_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.target_dir = Some(dir.into());
        self
    }

    /// Sets [`Self::target_dir_property`].
    pub fn with_target_dir_property(mut self, prop: impl Into<String>) -> Self {
        self.target_dir_property = Some(prop.into());
        self
    }

    /// Sets an installer log path.
    pub fn with_log_file(mut self, log: impl Into<PathBuf>) -> Self {
        self.log_file = Some(log.into());
        self
    }

    /// Adds a `PROPERTY=VALUE` entry (for MSI or WiX Burn).
    pub fn with_property(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    /// Sets [`Self::silent_args`].
    pub fn with_silent_args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.silent_args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Controls `-AllowUnsigned` for MSIX/AppX installs.
    pub fn with_allow_unsigned_appx(mut self, allow: bool) -> Self {
        self.allow_unsigned_appx = allow;
        self
    }

    /// Sets [`Self::extra_success_codes`].
    pub fn with_extra_success_codes<I>(mut self, codes: I) -> Self
    where
        I: IntoIterator<Item = i32>,
    {
        self.extra_success_codes = codes.into_iter().collect();
        self
    }

    /// Sets [`Self::extra_reboot_codes`].
    pub fn with_extra_reboot_codes<I>(mut self, codes: I) -> Self
    where
        I: IntoIterator<Item = i32>,
    {
        self.extra_reboot_codes = codes.into_iter().collect();
        self
    }

    /// Sets [`Self::msiexec_executable`].
    pub fn with_msiexec_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.msiexec_executable = Some(executable.into());
        self
    }

    /// Sets [`Self::powershell_executable`].
    pub fn with_powershell_executable(mut self, executable: impl Into<PathBuf>) -> Self {
        self.powershell_executable = Some(executable.into());
        self
    }

    /// Sets [`Self::max_download_bytes`].
    pub fn with_max_download_bytes(mut self, limit: u64) -> Self {
        self.max_download_bytes = limit;
        self
    }

    /// Sets [`Self::max_extract_bytes`].
    pub fn with_max_extract_bytes(mut self, limit: u64) -> Self {
        self.max_extract_bytes = limit;
        self
    }
}

/// Successful installer exit classification.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitOutcome {
    /// Completed cleanly (`0`).
    Success,
    /// Succeeded, but a reboot is pending (`3010`).
    RebootRequired,
    /// Succeeded and the installer initiated a system restart (`1641`).
    RebootInitiated,
}

/// Detailed result returned after running or extracting a Windows installer.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstallOutcome {
    /// Installer format that ran.
    pub kind: InstallerKind,
    /// Whether portable installation/extraction mode was used.
    pub mode_portable: bool,
    /// Raw process exit code (`0` for direct ZIP extraction).
    pub exit_code: i32,
    /// Interpreted success classification.
    pub exit_outcome: ExitOutcome,
    /// Target installation/extraction directory when set.
    pub target_dir: Option<PathBuf>,
    /// Number of payload files extracted in ZIP portable mode (`0` when delegated to an executable).
    pub extracted_files: usize,
}

/// Planned non-shell process command ready for inspection or execution.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedCommand {
    /// Program to execute directly (never a shell).
    pub program: PathBuf,
    /// Positional arguments passed to `program`.
    pub args: Vec<String>,
    /// Special trailing unquoted NSIS `/D=<path>` argument, rendered unquoted via `raw_arg` on Windows.
    pub nsis_raw_target_dir: Option<PathBuf>,
}

/// Failure planning, downloading, verifying, extracting, or running a Windows installer.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// Invalid URL, SHA-256, path, property name/value, or configuration.
    Invalid(&'static str),
    /// Requested option or mode is not supported for this installer format.
    UnsupportedOption(String),
    /// HTTPS download failed.
    Http(reqwest::Error),
    /// Remote server returned non-success HTTP status or disallowed redirect.
    Status(StatusCode),
    /// Remote payload exceeded [`InstallRequest::max_download_bytes`].
    DownloadLimitExceeded,
    /// Verified SHA-256 digest did not match the expected lowercase 64-hex string.
    ChecksumMismatch {
        /// Caller-provided expected SHA-256 hex digest.
        expected: String,
        /// Actual computed SHA-256 hex digest.
        actual: String,
    },
    /// Filesystem or process spawn error.
    Io(io::Error),
    /// ZIP archive / OPC extraction failure.
    Zip(String),
    /// User or policy cancelled setup (MSI `1602`, Inno `2`/`5`, NSIS `1`).
    UserCancelled(i32),
    /// Fatal installation failure with mapped diagnosis.
    FatalInstallError {
        /// Installer exit code.
        code: i32,
        /// Human-readable cause.
        detail: &'static str,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
    /// Another Windows Installer transaction is already active (`1618`).
    AnotherInstallInProgress,
    /// Windows Installer could not open the MSI package (`1619`).
    PackageOpenFailed,
    /// System policy prohibited installation (`1625`).
    PolicyProhibited,
    /// Another version of this product is already installed (`1638`).
    AnotherVersionInstalled,
    /// Unclassified non-zero installer exit code.
    CommandFailed {
        /// Exit code (`-1` if terminated by signal).
        code: i32,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) => write!(f, "invalid installer request: {msg}"),
            Self::UnsupportedOption(msg) => write!(f, "unsupported installer option: {msg}"),
            Self::Http(err) => write!(f, "installer download: {err}"),
            Self::Status(status) => write!(f, "installer download HTTP {status}"),
            Self::DownloadLimitExceeded => f.write_str("installer download exceeded byte limit"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(f, "SHA-256 mismatch: expected {expected}, got {actual}")
            }
            Self::Io(err) => write!(f, "installer I/O: {err}"),
            Self::Zip(msg) => write!(f, "portable archive extraction: {msg}"),
            Self::UserCancelled(code) => write!(f, "installer cancelled (exit code {code})"),
            Self::FatalInstallError { code, detail, .. } => {
                write!(f, "installer failed (exit code {code}): {detail}")
            }
            Self::AnotherInstallInProgress => {
                f.write_str("another Windows Installer transaction is in progress (1618)")
            }
            Self::PackageOpenFailed => {
                f.write_str("Windows Installer could not open package (1619)")
            }
            Self::PolicyProhibited => {
                f.write_str("installation prohibited by system policy (1625)")
            }
            Self::AnotherVersionInstalled => {
                f.write_str("another version of this product is already installed (1638)")
            }
            Self::CommandFailed { code, stderr } => write!(
                f,
                "installer exited with code {code}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Http(err) => Some(err),
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

fn validate_safe_text(value: &str, msg: &'static str) -> Result<(), Error> {
    if value.is_empty()
        || value
            .chars()
            .any(|c| c == '\0' || c.is_control() || c == '"')
    {
        return Err(Error::Invalid(msg));
    }
    Ok(())
}

fn validate_property_key(key: &str) -> Result<(), Error> {
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
    {
        return Err(Error::Invalid("invalid installer property name"));
    }
    Ok(())
}

fn validate_sha256_hex(hex: &str) -> Result<String, Error> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Invalid("expected 64-character hex SHA-256 digest"));
    }
    Ok(hex.to_ascii_lowercase())
}

/// Strips a Windows verbatim drive prefix (`\\?\X:\`) so PowerShell appx cmdlets
/// receive a normal drive path. Non-drive verbatim prefixes (`\\?\UNC\...`) are left
/// untouched and therefore still fail the MSIX wildcard check.
fn normalize_verbatim_drive_prefix(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix(r"\\?\")
        && rest.len() >= 3
        && rest.as_bytes()[0].is_ascii_alphabetic()
        && rest.as_bytes()[1] == b':'
        && rest.as_bytes()[2] == b'\\'
    {
        return rest;
    }
    path
}

fn validate_target_dir(path: &Path, require_absolute: bool) -> Result<(), Error> {
    let text = path
        .to_str()
        .ok_or(Error::Invalid("target directory must be valid UTF-8"))?;
    validate_safe_text(text, "unsafe characters in target directory")?;
    if require_absolute && !path.is_absolute() {
        return Err(Error::Invalid("target directory must be an absolute path"));
    }
    Ok(())
}

fn validate_arg_list(args: &[String], msg: &'static str) -> Result<(), Error> {
    for arg in args {
        if arg.chars().any(|c| c == '\0' || c.is_control()) {
            return Err(Error::Invalid(msg));
        }
    }
    Ok(())
}

fn system32_executable(relative: &str, fallback: &str) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("WINDIR")) {
            let candidate = PathBuf::from(root).join("System32").join(relative);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let _ = relative;
    PathBuf::from(fallback)
}

fn msiexec_path(req: &InstallRequest) -> PathBuf {
    req.msiexec_executable
        .clone()
        .unwrap_or_else(|| system32_executable("msiexec.exe", "msiexec"))
}

fn powershell_path(req: &InstallRequest) -> PathBuf {
    req.powershell_executable.clone().unwrap_or_else(|| {
        system32_executable(r"WindowsPowerShell\v1.0\powershell.exe", "powershell")
    })
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[((b0 & 0x03) << 4 | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((b1 & 0x0F) << 2 | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Plans the exact process invocation for `installer_path` and `req`.
///
/// Direct OPC/NuGet ZIP extractions in [`InstallMode::Portable`] do not spawn an external installer
/// and therefore return `Ok(None)`.
pub fn plan_install(
    installer_path: &Path,
    req: &InstallRequest,
) -> Result<Option<PlannedCommand>, Error> {
    let inst_str = installer_path
        .to_str()
        .ok_or(Error::Invalid("installer path must be valid UTF-8"))?;
    validate_safe_text(inst_str, "unsafe characters in installer path")?;
    validate_arg_list(&req.silent_args, "unsafe characters in silent_args")?;
    if let InstallMode::Portable(cfg) = &req.mode {
        validate_arg_list(&cfg.extra_args, "unsafe characters in extra_args")?;
    }

    match (&req.mode, req.kind) {
        (InstallMode::Portable(cfg), InstallerKind::Msix | InstallerKind::Appx) => {
            validate_target_dir(&cfg.target_dir, false)?;
            if cfg.allow_archive_extraction {
                return Ok(None);
            }
            if let Some(unpacker) = &cfg.external_unpacker {
                let mut args = cfg.extra_args.clone();
                args.push(inst_str.to_owned());
                return Ok(Some(PlannedCommand {
                    program: unpacker.clone(),
                    args,
                    nsis_raw_target_dir: None,
                }));
            }
            Err(Error::UnsupportedOption(
                "MSIX/AppX portable mode requires allow_archive_extraction or external_unpacker"
                    .to_owned(),
            ))
        }
        (InstallMode::Portable(cfg), InstallerKind::Squirrel) => {
            validate_target_dir(&cfg.target_dir, false)?;
            if cfg.allow_archive_extraction
                && installer_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| {
                        e.eq_ignore_ascii_case("nupkg") || e.eq_ignore_ascii_case("zip")
                    })
            {
                return Ok(None);
            }
            if let Some(unpacker) = &cfg.external_unpacker {
                let mut args = cfg.extra_args.clone();
                args.push(inst_str.to_owned());
                return Ok(Some(PlannedCommand {
                    program: unpacker.clone(),
                    args,
                    nsis_raw_target_dir: None,
                }));
            }
            if cfg.allow_archive_extraction {
                return Err(Error::UnsupportedOption(
                    "Squirrel EXE portable extraction requires a .nupkg payload or external_unpacker"
                        .to_owned(),
                ));
            }
            Err(Error::UnsupportedOption(
                "Squirrel portable mode requires a .nupkg package with allow_archive_extraction or external_unpacker"
                    .to_owned(),
            ))
        }
        (InstallMode::Portable(cfg), InstallerKind::Msi) => {
            validate_target_dir(&cfg.target_dir, true)?;
            let mut args = vec![
                "/a".to_owned(),
                inst_str.to_owned(),
                "/qn".to_owned(),
                format!("TARGETDIR={}", cfg.target_dir.display()),
            ];
            push_msi_properties_and_log(&mut args, req)?;
            args.extend(cfg.extra_args.iter().cloned());
            Ok(Some(PlannedCommand {
                program: msiexec_path(req),
                args,
                nsis_raw_target_dir: None,
            }))
        }
        (InstallMode::Standard, InstallerKind::Msi) => {
            let mut args = vec![
                "/i".to_owned(),
                inst_str.to_owned(),
                "/qn".to_owned(),
                "/norestart".to_owned(),
            ];
            match req.scope {
                InstallScope::Machine => args.push("ALLUSERS=1".to_owned()),
                InstallScope::User => {
                    args.push("ALLUSERS=".to_owned());
                    args.push("MSIINSTALLPERUSER=1".to_owned());
                }
                InstallScope::Default => {}
            }
            if let Some(dir) = &req.target_dir {
                validate_target_dir(dir, false)?;
                let prop = req.target_dir_property.as_deref().unwrap_or("TARGETDIR");
                validate_property_key(prop)?;
                args.push(format!("{prop}={}", dir.display()));
            }
            push_msi_properties_and_log(&mut args, req)?;
            Ok(Some(PlannedCommand {
                program: msiexec_path(req),
                args,
                nsis_raw_target_dir: None,
            }))
        }
        (InstallMode::Standard, InstallerKind::Msix | InstallerKind::Appx) => {
            if req.target_dir.is_some() {
                return Err(Error::UnsupportedOption(
                    "MSIX/AppX standard installs do not accept a custom target_dir".to_owned(),
                ));
            }
            let msix_path = normalize_verbatim_drive_prefix(inst_str);
            if msix_path.contains(['*', '?', '[', ']']) {
                return Err(Error::Invalid("wildcard characters in MSIX/AppX path"));
            }
            let pkg_b64 = encode_base64(msix_path.as_bytes());
            let pkg_expr = format!(
                "([System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{pkg_b64}')))"
            );
            let mut ps = match req.scope {
                InstallScope::Machine => format!(
                    "Add-AppxProvisionedPackage -Online -PackagePath {pkg_expr} -SkipLicense"
                ),
                InstallScope::User | InstallScope::Default => {
                    let mut cmd =
                        format!("Add-AppxPackage -Path {pkg_expr} -ForceApplicationShutdown");
                    if req.allow_unsigned_appx {
                        cmd.push_str(" -AllowUnsigned");
                    }
                    cmd
                }
            };
            if let Some(log) = &req.log_file {
                let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
                validate_safe_text(log_str, "unsafe characters in log path")?;
                let log_b64 = encode_base64(log_str.as_bytes());
                ps.push_str(&format!(
                    " *>&1 | Out-File -LiteralPath ([System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{log_b64}'))) -Encoding utf8"
                ));
            }
            Ok(Some(PlannedCommand {
                program: powershell_path(req),
                args: vec![
                    "-NoProfile".to_owned(),
                    "-NonInteractive".to_owned(),
                    "-Command".to_owned(),
                    ps,
                ],
                nsis_raw_target_dir: None,
            }))
        }
        (mode, InstallerKind::Nsis) => {
            let effective_dir = match mode {
                InstallMode::Portable(cfg) => Some(&cfg.target_dir),
                InstallMode::Standard => req.target_dir.as_ref(),
            };
            let mut args = vec!["/S".to_owned()];
            if let InstallMode::Portable(cfg) = mode {
                args.extend(cfg.extra_args.iter().cloned());
            }
            let nsis_raw_target_dir = if let Some(dir) = effective_dir {
                validate_target_dir(dir, true)?;
                Some(dir.clone())
            } else {
                None
            };
            Ok(Some(PlannedCommand {
                program: installer_path.to_path_buf(),
                args,
                nsis_raw_target_dir,
            }))
        }
        (mode, InstallerKind::InnoSetup) => {
            let mut args = vec![
                "/VERYSILENT".to_owned(),
                "/SUPPRESSMSGBOXES".to_owned(),
                "/NORESTART".to_owned(),
                "/SP-".to_owned(),
            ];
            let effective_dir = match mode {
                InstallMode::Portable(cfg) => {
                    args.push("/CURRENTUSER".to_owned());
                    args.push("/NOICONS".to_owned());
                    Some(&cfg.target_dir)
                }
                InstallMode::Standard => {
                    match req.scope {
                        InstallScope::User => args.push("/CURRENTUSER".to_owned()),
                        InstallScope::Machine => args.push("/ALLUSERS".to_owned()),
                        InstallScope::Default => {}
                    }
                    req.target_dir.as_ref()
                }
            };
            if let Some(dir) = effective_dir {
                validate_target_dir(dir, false)?;
                args.push(format!("/DIR={}", dir.display()));
            }
            if let Some(log) = &req.log_file {
                let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
                validate_safe_text(log_str, "unsafe characters in log path")?;
                args.push(format!("/LOG={log_str}"));
            }
            if let InstallMode::Portable(cfg) = mode {
                args.extend(cfg.extra_args.iter().cloned());
            }
            Ok(Some(PlannedCommand {
                program: installer_path.to_path_buf(),
                args,
                nsis_raw_target_dir: None,
            }))
        }
        (InstallMode::Standard, InstallerKind::Squirrel) => {
            if req.target_dir.is_some() {
                return Err(Error::UnsupportedOption(
                    "Squirrel.Windows installers do not accept a custom target_dir".to_owned(),
                ));
            }
            Ok(Some(PlannedCommand {
                program: installer_path.to_path_buf(),
                args: vec!["--silent".to_owned()],
                nsis_raw_target_dir: None,
            }))
        }
        (InstallMode::Standard, InstallerKind::WixBurn) => {
            let mut args = vec![
                "/install".to_owned(),
                "/quiet".to_owned(),
                "/norestart".to_owned(),
            ];
            if let Some(log) = &req.log_file {
                let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
                validate_safe_text(log_str, "unsafe characters in log path")?;
                args.push("/log".to_owned());
                args.push(log_str.to_owned());
            }
            if let Some(dir) = &req.target_dir {
                validate_target_dir(dir, false)?;
                let prop = req
                    .target_dir_property
                    .as_deref()
                    .unwrap_or("InstallFolder");
                validate_property_key(prop)?;
                args.push(format!("{prop}={}", dir.display()));
            }
            for (k, v) in &req.properties {
                validate_property_key(k)?;
                validate_safe_text(v, "unsafe characters in bundle property")?;
                args.push(format!("{k}={v}"));
            }
            Ok(Some(PlannedCommand {
                program: installer_path.to_path_buf(),
                args,
                nsis_raw_target_dir: None,
            }))
        }
        (InstallMode::Portable(cfg), InstallerKind::WixBurn) => {
            validate_target_dir(&cfg.target_dir, false)?;
            if let Some(unpacker) = &cfg.external_unpacker {
                let mut args = cfg.extra_args.clone();
                args.push(inst_str.to_owned());
                return Ok(Some(PlannedCommand {
                    program: unpacker.clone(),
                    args,
                    nsis_raw_target_dir: None,
                }));
            }
            Err(Error::UnsupportedOption(
                "WiX Burn portable mode requires external_unpacker (e.g. dark/wix toolset)"
                    .to_owned(),
            ))
        }
        (mode, InstallerKind::CustomExe) => {
            let mut args = req.silent_args.clone();
            if let InstallMode::Portable(cfg) = mode {
                if let Some(unpacker) = &cfg.external_unpacker {
                    let mut uargs = cfg.extra_args.clone();
                    uargs.push(inst_str.to_owned());
                    return Ok(Some(PlannedCommand {
                        program: unpacker.clone(),
                        args: uargs,
                        nsis_raw_target_dir: None,
                    }));
                }
                if args.is_empty() && cfg.extra_args.is_empty() {
                    return Err(Error::UnsupportedOption(
                        "CustomExe portable mode requires silent_args, extra_args, or external_unpacker"
                            .to_owned(),
                    ));
                }
                args.extend(cfg.extra_args.iter().cloned());
            } else if args.is_empty() {
                return Err(Error::Invalid("CustomExe requires silent_args"));
            }
            Ok(Some(PlannedCommand {
                program: installer_path.to_path_buf(),
                args,
                nsis_raw_target_dir: None,
            }))
        }
    }
}

fn push_msi_properties_and_log(args: &mut Vec<String>, req: &InstallRequest) -> Result<(), Error> {
    for (k, v) in &req.properties {
        validate_property_key(k)?;
        validate_safe_text(v, "unsafe characters in MSI property")?;
        args.push(format!("{k}={v}"));
    }
    if let Some(log) = &req.log_file {
        let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
        validate_safe_text(log_str, "unsafe characters in log path")?;
        args.push("/L*v".to_owned());
        args.push(log_str.to_owned());
    }
    Ok(())
}

/// Plans uninstallation of an MSI product code (`{GUID}`) or `.msi` path.
///
/// Leading `/` or `-` switches and inputs that are neither a braced product-code
/// GUID nor a `.msi` file path are rejected.
pub fn plan_uninstall_msi(
    msi_or_product_code: &str,
    log_file: Option<&Path>,
    msiexec_executable: Option<&Path>,
) -> Result<PlannedCommand, Error> {
    if msi_or_product_code.is_empty() || msi_or_product_code.starts_with(['/', '-']) {
        return Err(Error::Invalid(
            "uninstall target must be an MSI product code GUID or .msi path",
        ));
    }
    validate_safe_text(msi_or_product_code, "unsafe characters in uninstall target")?;
    if msi_or_product_code.starts_with('{') {
        if !is_product_code_guid(msi_or_product_code) {
            return Err(Error::Invalid("invalid MSI product code GUID"));
        }
    } else {
        let is_msi_path = Path::new(msi_or_product_code)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"));
        if !is_msi_path {
            return Err(Error::Invalid(
                "uninstall target must be an MSI product code GUID or .msi path",
            ));
        }
    }
    let mut args = vec![
        "/x".to_owned(),
        msi_or_product_code.to_owned(),
        "/qn".to_owned(),
        "/norestart".to_owned(),
    ];
    if let Some(log) = log_file {
        let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
        validate_safe_text(log_str, "unsafe characters in log path")?;
        args.push("/L*v".to_owned());
        args.push(log_str.to_owned());
    }
    Ok(PlannedCommand {
        program: msiexec_executable
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("msiexec")),
        args,
        nsis_raw_target_dir: None,
    })
}

fn is_product_code_guid(value: &str) -> bool {
    let Some(inner) = value
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    let parts: Vec<&str> = inner.split('-').collect();
    let expected_lengths = [8usize, 4, 4, 4, 12];
    parts.len() == expected_lengths.len()
        && parts.iter().zip(expected_lengths).all(|(part, len)| {
            part.len() == len && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// Plans silent uninstallation of a WiX Burn bootstrapper.
pub fn plan_uninstall_wix_burn(
    bundle_exe: &Path,
    log_file: Option<&Path>,
) -> Result<PlannedCommand, Error> {
    let mut args = vec![
        "/uninstall".to_owned(),
        "/quiet".to_owned(),
        "/norestart".to_owned(),
    ];
    if let Some(log) = log_file {
        let log_str = log.to_str().ok_or(Error::Invalid("invalid log path"))?;
        validate_safe_text(log_str, "unsafe characters in log path")?;
        args.push("/log".to_owned());
        args.push(log_str.to_owned());
    }
    Ok(PlannedCommand {
        program: bundle_exe.to_path_buf(),
        args,
        nsis_raw_target_dir: None,
    })
}

/// Plans silent uninstallation via Squirrel `Update.exe --uninstall -s`.
pub fn plan_uninstall_squirrel(update_exe: &Path) -> PlannedCommand {
    PlannedCommand {
        program: update_exe.to_path_buf(),
        args: vec!["--uninstall".to_owned(), "-s".to_owned()],
        nsis_raw_target_dir: None,
    }
}

/// Interprets an installer process exit code into [`ExitOutcome`] or a structured [`Error`].
pub fn classify_exit_code(
    kind: InstallerKind,
    code: i32,
    extra_success: &[i32],
    extra_reboot: &[i32],
    stderr: Vec<u8>,
) -> Result<ExitOutcome, Error> {
    let stderr = sanitize_stderr(&String::from_utf8_lossy(&stderr)).into_bytes();
    // Inno Setup exit code 8 means a required system restart is pending. It is
    // a hard failure even if a caller also lists 8 in extra_success_codes or
    // extra_reboot_codes; the overrides must never mask it.
    if kind == InstallerKind::InnoSetup && code == 8 {
        return Err(Error::FatalInstallError {
            code,
            detail: "Inno Setup cannot proceed until the system is restarted; restart Windows and retry the installation",
            stderr,
        });
    }
    if extra_success.contains(&code) {
        return Ok(ExitOutcome::Success);
    }
    if extra_reboot.contains(&code) {
        return Ok(ExitOutcome::RebootRequired);
    }
    match kind {
        InstallerKind::Msi | InstallerKind::WixBurn => match code {
            0 => Ok(ExitOutcome::Success),
            3010 => Ok(ExitOutcome::RebootRequired),
            1641 => Ok(ExitOutcome::RebootInitiated),
            1602 => Err(Error::UserCancelled(code)),
            1603 => Err(Error::FatalInstallError {
                code,
                detail: "fatal error during Windows Installer installation",
                stderr,
            }),
            1618 => Err(Error::AnotherInstallInProgress),
            1619 => Err(Error::PackageOpenFailed),
            1625 => Err(Error::PolicyProhibited),
            1638 => Err(Error::AnotherVersionInstalled),
            _ => Err(Error::CommandFailed { code, stderr }),
        },
        InstallerKind::InnoSetup => match code {
            0 => Ok(ExitOutcome::Success),
            2 | 5 => Err(Error::UserCancelled(code)),
            1 => Err(Error::FatalInstallError {
                code,
                detail: "Inno Setup failed to initialize",
                stderr,
            }),
            3 | 4 | 6 | 7 => Err(Error::FatalInstallError {
                code,
                detail: "Inno Setup reported an installation error",
                stderr,
            }),
            _ => Err(Error::CommandFailed { code, stderr }),
        },
        InstallerKind::Nsis => match code {
            0 => Ok(ExitOutcome::Success),
            1 => Err(Error::UserCancelled(code)),
            2 => Err(Error::FatalInstallError {
                code,
                detail: "NSIS setup script aborted",
                stderr,
            }),
            _ => Err(Error::CommandFailed { code, stderr }),
        },
        InstallerKind::Msix | InstallerKind::Appx => match code {
            0 => Ok(ExitOutcome::Success),
            3010 => Ok(ExitOutcome::RebootRequired),
            _ => Err(Error::CommandFailed { code, stderr }),
        },
        InstallerKind::Squirrel | InstallerKind::CustomExe => match code {
            0 => Ok(ExitOutcome::Success),
            _ => Err(Error::CommandFailed { code, stderr }),
        },
    }
}

/// Blocking verified downloader and Windows installer runner.
#[derive(Clone, Debug, Default)]
pub struct WinInstaller {
    #[cfg(feature = "installers-https")]
    client: Option<Client>,
}

impl WinInstaller {
    /// Creates an offline [`WinInstaller`] for local installer verification and extraction
    /// without initializing an HTTP/TLS client.
    pub fn offline() -> Self {
        Self {
            #[cfg(feature = "installers-https")]
            client: None,
        }
    }

    /// Creates a new [`WinInstaller`] enforcing HTTPS-only redirects.
    #[cfg(feature = "installers-https")]
    pub fn new() -> Result<Self, Error> {
        let client = shared_https_client()?.clone();
        Ok(Self {
            client: Some(client),
        })
    }

    /// Creates a [`WinInstaller`] with an explicit HTTP timeout.
    #[cfg(feature = "installers-https")]
    pub fn with_timeout(timeout: Duration) -> Result<Self, Error> {
        let client = build_https_client(timeout)?;
        Ok(Self {
            client: Some(client),
        })
    }

    /// Downloads `url` over HTTPS, verifies its SHA-256 digest, and installs/extracts per `req`.
    #[cfg(feature = "installers-https")]
    pub fn install_https(
        &self,
        url: &str,
        expected_sha256: &str,
        req: &InstallRequest,
    ) -> Result<InstallOutcome, Error> {
        let parsed = reqwest::Url::parse(url).map_err(|_| Error::Invalid("invalid HTTPS URL"))?;
        if !validate_https_url(&parsed) {
            return Err(Error::Invalid(
                "installer URL must use public HTTPS without credentials",
            ));
        }
        let expected = validate_sha256_hex(expected_sha256)?;
        let client = match &self.client {
            Some(c) => c,
            None => shared_https_client()?,
        };
        let resp = client
            .get(parsed.clone())
            .send()
            .map_err(|e| Error::Http(e.without_url()))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Status(status));
        }
        if resp
            .content_length()
            .is_some_and(|len| len > req.max_download_bytes)
        {
            return Err(Error::DownloadLimitExceeded);
        }

        let staging = TempDir::new().map_err(Error::Io)?;
        let filename = staged_filename(req.kind, &parsed);
        let staged_path = staging.path().join(filename);
        let verified_file =
            stream_and_verify(resp, &staged_path, req.max_download_bytes, &expected)?;
        self.execute_verified(&staged_path, Some(verified_file), req)
    }

    /// Verifies a local installer artifact against `expected_sha256` and installs/extracts per `req`.
    ///
    /// `installer_path` must be absolute. The verified bytes are staged from the
    /// already-opened, hash-verified file handle into a private temporary
    /// directory before any external process is started, so the executed path is
    /// never the original caller-supplied path and cannot be swapped after
    /// verification. Portable extraction writes files incrementally; if it fails
    /// partway, files already written to the target directory remain and the
    /// caller should treat the target as partially populated.
    pub fn install_local(
        &self,
        installer_path: &Path,
        expected_sha256: &str,
        req: &InstallRequest,
    ) -> Result<InstallOutcome, Error> {
        if !installer_path.is_absolute() {
            return Err(Error::Invalid("installer path must be an absolute path"));
        }
        let expected = validate_sha256_hex(expected_sha256)?;
        let verified_file = verify_file_sha256(installer_path, &expected)?;
        self.execute_verified(installer_path, Some(verified_file), req)
    }

    fn execute_verified(
        &self,
        installer_path: &Path,
        mut verified_file: Option<File>,
        req: &InstallRequest,
    ) -> Result<InstallOutcome, Error> {
        let planned = plan_install(installer_path, req)?;
        match planned {
            None => {
                let InstallMode::Portable(cfg) = &req.mode else {
                    return Err(Error::Invalid("direct extraction requires portable mode"));
                };
                let mut file = match verified_file.take() {
                    Some(f) => f,
                    None => File::open(installer_path).map_err(Error::Io)?,
                };
                file.rewind().map_err(Error::Io)?;
                let (file, count) =
                    extract_portable_zip(file, &cfg.target_dir, req.kind, req.max_extract_bytes)?;
                if cfg.keep_installer_copy
                    && let Some(name) = installer_path.file_name().and_then(|s| s.to_str())
                    && !is_unsafe_archive_segment(name)
                {
                    let mut src = file;
                    src.rewind().map_err(Error::Io)?;
                    let dst_path = prepare_safe_file_target(&cfg.target_dir, Path::new(name))?;
                    let mut dst = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(dst_path)
                        .map_err(Error::Io)?;
                    let limit = req.max_download_bytes;
                    let mut limited = (&mut src).take(limit.saturating_add(1));
                    let copied = io::copy(&mut limited, &mut dst).map_err(Error::Io)?;
                    if copied > limit {
                        return Err(Error::DownloadLimitExceeded);
                    }
                }
                Ok(InstallOutcome {
                    kind: req.kind,
                    mode_portable: true,
                    exit_code: 0,
                    exit_outcome: ExitOutcome::Success,
                    target_dir: Some(cfg.target_dir.clone()),
                    extracted_files: count,
                })
            }
            Some(_) => {
                let staging = TempDir::new().map_err(Error::Io)?;
                let staged_path = staging
                    .path()
                    .join(staged_installer_filename(installer_path, req.kind));
                let mut source = verified_file
                    .take()
                    .ok_or(Error::Invalid("verified installer handle is unavailable"))?;
                source.rewind().map_err(Error::Io)?;
                let mut staged = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&staged_path)
                    .map_err(Error::Io)?;
                io::copy(&mut source, &mut staged).map_err(Error::Io)?;
                staged.sync_all().map_err(Error::Io)?;
                drop(staged);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = source.metadata().map_err(Error::Io)?.permissions().mode() & 0o777;
                    fs::set_permissions(&staged_path, fs::Permissions::from_mode(mode))
                        .map_err(Error::Io)?;
                }
                let cmd_plan = plan_install(&staged_path, req)?.ok_or(Error::Invalid(
                    "installer staging did not produce a command",
                ))?;
                let output = run_planned(&cmd_plan)?;
                let code = output.status.code().unwrap_or(-1);
                let exit_outcome = classify_exit_code(
                    req.kind,
                    code,
                    &req.extra_success_codes,
                    &req.extra_reboot_codes,
                    output.stderr,
                )?;
                let (mode_portable, target_dir) = match &req.mode {
                    InstallMode::Portable(cfg) => (true, Some(cfg.target_dir.clone())),
                    InstallMode::Standard => (false, req.target_dir.clone()),
                };
                drop(staging);
                Ok(InstallOutcome {
                    kind: req.kind,
                    mode_portable,
                    exit_code: code,
                    exit_outcome,
                    target_dir,
                    extracted_files: 0,
                })
            }
        }
    }
}

fn staged_installer_filename(installer_path: &Path, kind: InstallerKind) -> String {
    if let Some(ext) = installer_path
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| {
            !ext.is_empty()
                && ext.len() <= 16
                && ext.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return format!("installer.{}", ext.to_ascii_lowercase());
    }
    match kind {
        InstallerKind::Msi => "installer.msi".to_owned(),
        InstallerKind::Msix => "installer.msix".to_owned(),
        InstallerKind::Appx => "installer.appx".to_owned(),
        InstallerKind::Squirrel => "installer.nupkg".to_owned(),
        InstallerKind::Nsis
        | InstallerKind::InnoSetup
        | InstallerKind::WixBurn
        | InstallerKind::CustomExe => "installer.exe".to_owned(),
    }
}

#[cfg(feature = "installers-https")]
fn shared_https_client() -> Result<&'static Client, Error> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    match CLIENT
        .get_or_init(|| build_https_client(Duration::from_secs(60)).map_err(|e| e.to_string()))
    {
        Ok(client) => Ok(client),
        Err(msg) => Err(Error::Io(io::Error::other(msg.clone()))),
    }
}

#[cfg(feature = "installers-https")]
fn validate_https_url(url: &reqwest::Url) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.cannot_be_a_base()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return !is_non_global_ip(ip);
    }
    !is_localhost_hostname(host)
}

#[cfg(feature = "installers-https")]
#[derive(Debug, Clone, Copy)]
struct GlobalOnlyResolver;

#[cfg(feature = "installers-https")]
fn validate_resolved_addrs(addrs: Vec<SocketAddr>) -> io::Result<Vec<SocketAddr>> {
    if addrs.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "host resolved to no addresses",
        ));
    }
    if addrs.iter().any(|addr| is_non_global_ip(addr.ip())) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "host resolved to a non-global address",
        ));
    }
    Ok(addrs)
}

#[cfg(feature = "installers-https")]
fn resolve_global_addrs(host: &str) -> io::Result<reqwest::dns::Addrs> {
    if host.is_empty() || is_localhost_hostname(host) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "resolution blocked for a local hostname",
        ));
    }
    let addrs: Vec<SocketAddr> = (host, 0).to_socket_addrs()?.collect();
    let addrs = validate_resolved_addrs(addrs)?;
    Ok(Box::new(addrs.into_iter()))
}

#[cfg(feature = "installers-https")]
impl reqwest::dns::Resolve for GlobalOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let result = resolve_global_addrs(name.as_str())
            .map_err(|err| -> Box<dyn StdError + Send + Sync> { Box::new(err) });
        Box::pin(std::future::ready(result))
    }
}

#[cfg(feature = "installers-https")]
fn build_https_client(timeout: Duration) -> Result<Client, Error> {
    let policy = Policy::custom(|attempt| {
        if validate_https_url(attempt.url()) && attempt.previous().len() <= MAX_REDIRECTS {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(30))
        .timeout(timeout)
        .redirect(policy)
        .dns_resolver(Arc::new(GlobalOnlyResolver))
        .build()
        .map_err(|e| Error::Http(e.without_url()))
}

#[cfg(feature = "installers-https")]
fn staged_filename(kind: InstallerKind, url: &reqwest::Url) -> &'static str {
    match kind {
        InstallerKind::Msi => "installer.msi",
        InstallerKind::Msix => "installer.msix",
        InstallerKind::Appx => "installer.appx",
        InstallerKind::Squirrel => {
            let last = url
                .path_segments()
                .and_then(|mut s| s.next_back())
                .unwrap_or("");
            if last.len() >= 6 && last[last.len() - 6..].eq_ignore_ascii_case(".nupkg") {
                "installer.nupkg"
            } else if last.len() >= 4 && last[last.len() - 4..].eq_ignore_ascii_case(".zip") {
                "installer.zip"
            } else {
                "installer.exe"
            }
        }
        InstallerKind::Nsis
        | InstallerKind::InnoSetup
        | InstallerKind::WixBurn
        | InstallerKind::CustomExe => "installer.exe",
    }
}

#[cfg(feature = "installers-https")]
fn stream_and_verify(
    mut reader: impl Read,
    dest: &Path,
    max_bytes: u64,
    expected_sha256: &str,
) -> Result<File, Error> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(Error::Io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(Error::Io)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err(Error::DownloadLimitExceeded);
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(Error::Io)?;
    }
    file.sync_all().map_err(Error::Io)?;
    let actual = hex_lower(&hasher.finalize());
    if actual != expected_sha256 {
        return Err(Error::ChecksumMismatch {
            expected: expected_sha256.to_owned(),
            actual,
        });
    }
    file.rewind().map_err(Error::Io)?;
    Ok(file)
}

fn verify_file_sha256(path: &Path, expected_sha256: &str) -> Result<File, Error> {
    let mut file = File::open(path).map_err(Error::Io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(Error::Io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hex_lower(&hasher.finalize());
    if actual != expected_sha256 {
        return Err(Error::ChecksumMismatch {
            expected: expected_sha256.to_owned(),
            actual,
        });
    }
    file.rewind().map_err(Error::Io)?;
    Ok(file)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn run_planned(plan: &PlannedCommand) -> Result<Output, Error> {
    let mut cmd = Command::new(&plan.program).args(&plan.args);
    if let Some(dir) = &plan.nsis_raw_target_dir {
        #[cfg(windows)]
        {
            // NSIS requires `/D=C:\Path With Spaces` as an unquoted raw trailing argument.
            cmd = cmd.raw_arg(format!("/D={}", dir.display()));
        }
        #[cfg(not(windows))]
        {
            cmd = cmd.arg(format!("/D={}", dir.display()));
        }
    }
    cmd.stdin(Stdio::null())
        .max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(DEFAULT_INSTALLER_TIMEOUT)
        .output()
        .map_err(|err| Error::Io(crate::exec_err_to_io(err)))
}

fn is_windows_reserved_stem(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn is_unsafe_archive_segment(segment: &str) -> bool {
    segment.is_empty()
        || segment == "."
        || segment == ".."
        || segment.ends_with(['.', ' '])
        || segment.chars().any(|c| c == '\0' || c.is_control())
        || is_windows_reserved_stem(segment)
}

/// Extracts payload files from a portable archive into `target_dir`.
///
/// Rejects archives that contain zero extractable payload files. Extraction is
/// incremental: if a later entry fails (unsafe path, symlink, size limit, or
/// I/O error), files extracted earlier remain in `target_dir`. Callers should
/// extract into a fresh directory or clean it on failure.
fn extract_portable_zip(
    file: File,
    target_dir: &Path,
    kind: InstallerKind,
    max_extract_bytes: u64,
) -> Result<(File, usize), Error> {
    ensure_safe_root(target_dir)?;
    let mut archive = ZipArchive::new(file).map_err(|e| Error::Zip(e.to_string()))?;
    if archive.len() > MAX_PORTABLE_ZIP_ENTRIES {
        return Err(Error::Zip(
            "archive exceeds maximum permitted entry count".to_owned(),
        ));
    }
    let mut total_written: u64 = 0;
    let mut extracted_files: usize = 0;
    let mut seen_paths = HashSet::new();

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| Error::Zip(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            return Err(Error::Zip(
                "symlinks inside installer archives are rejected".to_owned(),
            ));
        }
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170_000;
            if file_type != 0 && file_type != 0o100_000 {
                return Err(Error::Zip(
                    "non-regular file entry inside installer archive is rejected".to_owned(),
                ));
            }
        }
        let raw_name = entry
            .name()
            .map_err(|e| Error::Zip(e.to_string()))?
            .into_owned();
        let rel = sanitize_relative_path(&raw_name)?;
        let Some(mapped) = map_portable_entry(kind, &rel) else {
            continue;
        };
        let key = mapped.to_string_lossy().to_ascii_lowercase();
        if !seen_paths.insert(key) {
            return Err(Error::Zip(format!(
                "duplicate archive path collision for `{}`",
                mapped.display()
            )));
        }
        let out_path = prepare_safe_file_target(target_dir, &mapped)?;
        let mut out_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)
            .map_err(Error::Io)?;
        let mut limited = entry.take(
            max_extract_bytes
                .saturating_sub(total_written)
                .saturating_add(1),
        );
        let mut buf = [0u8; 32 * 1024];
        loop {
            let n = limited.read(&mut buf).map_err(Error::Io)?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > max_extract_bytes {
                return Err(Error::Zip(
                    "portable extraction exceeded max_extract_bytes limit".to_owned(),
                ));
            }
            out_file.write_all(&buf[..n]).map_err(Error::Io)?;
        }
        extracted_files += 1;
    }
    if extracted_files == 0 {
        return Err(Error::Zip(
            "portable archive contained no extractable payload files".to_owned(),
        ));
    }
    Ok((archive.into_inner(), extracted_files))
}

fn metadata_is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse_point = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let reparse_point = false;
    meta.file_type().is_symlink() || reparse_point
}

fn ensure_safe_root(root: &Path) -> Result<(), Error> {
    let absolute = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir().map_err(Error::Io)?.join(root)
    };
    let mut current = PathBuf::new();
    let mut saw_root = false;
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => current.push(prefix.as_os_str()),
            Component::RootDir => {
                current.push(component.as_os_str());
                saw_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(Error::Zip(
                    "destination path must not contain `..`".to_owned(),
                ));
            }
            Component::Normal(segment) => {
                current.push(segment);
                match fs::symlink_metadata(&current) {
                    Ok(meta) => {
                        if metadata_is_link(&meta) {
                            return Err(Error::Zip(format!(
                                "refusing to extract into symlink or reparse point `{}`",
                                current.display()
                            )));
                        }
                        if !meta.is_dir() {
                            return Err(Error::Io(io::Error::new(
                                io::ErrorKind::NotADirectory,
                                "target directory is not a directory",
                            )));
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        fs::create_dir(&current).map_err(Error::Io)?;
                        let meta = fs::symlink_metadata(&current).map_err(Error::Io)?;
                        if metadata_is_link(&meta) || !meta.is_dir() {
                            return Err(Error::Zip(format!(
                                "unsafe target directory `{}`",
                                current.display()
                            )));
                        }
                    }
                    Err(err) => return Err(Error::Io(err)),
                }
            }
        }
    }
    if !saw_root || current.as_os_str().is_empty() {
        return Err(Error::Zip(
            "target directory must be an absolute path".to_owned(),
        ));
    }
    Ok(())
}

fn prepare_safe_parent_dirs(root: &Path, relative_parent: Option<&Path>) -> Result<(), Error> {
    ensure_safe_root(root)?;
    let Some(parent) = relative_parent else {
        return Ok(());
    };
    let mut current = root.to_path_buf();
    for component in parent.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(segment) => {
                current.push(segment);
                match fs::symlink_metadata(&current) {
                    Ok(meta) => {
                        if metadata_is_link(&meta) {
                            return Err(Error::Zip(format!(
                                "refusing to traverse symlink or reparse point `{}`",
                                current.display()
                            )));
                        }
                        if !meta.is_dir() {
                            return Err(Error::Io(io::Error::new(
                                io::ErrorKind::NotADirectory,
                                "destination parent is not a directory",
                            )));
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        fs::create_dir(&current).map_err(Error::Io)?;
                    }
                    Err(err) => return Err(Error::Io(err)),
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::Zip("unsafe relative destination path".to_owned()));
            }
        }
    }
    Ok(())
}

fn prepare_safe_file_target(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    let parent = relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    prepare_safe_parent_dirs(root, parent)?;
    let out_path = root.join(relative);
    match fs::symlink_metadata(&out_path) {
        Ok(meta) if metadata_is_link(&meta) => Err(Error::Zip(format!(
            "refusing to write through symlink or reparse point `{}`",
            out_path.display()
        ))),
        Ok(_) => Err(Error::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination file already exists",
        ))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(out_path),
        Err(err) => Err(Error::Io(err)),
    }
}

fn sanitize_relative_path(name: &str) -> Result<PathBuf, Error> {
    if name.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(Error::Zip(format!("unsafe archive path `{name}`")));
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(Error::Zip(format!("unsafe archive path `{name}`")));
    }
    let mut rel = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(seg) => {
                let seg_str = seg
                    .to_str()
                    .ok_or_else(|| Error::Zip(format!("non-UTF-8 archive path `{name}`")))?;
                if is_unsafe_archive_segment(seg_str) {
                    return Err(Error::Zip(format!("unsafe archive path `{name}`")));
                }
                rel.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::Zip(format!("unsafe archive path `{name}`")));
            }
        }
    }
    if rel.as_os_str().is_empty() {
        return Err(Error::Zip("empty archive entry path".to_owned()));
    }
    Ok(rel)
}

fn map_portable_entry(kind: InstallerKind, rel: &Path) -> Option<PathBuf> {
    let rel_str = rel.to_string_lossy();
    match kind {
        InstallerKind::Msix | InstallerKind::Appx => {
            let first_is_appx_meta = matches!(
                rel.components().next(),
                Some(Component::Normal(seg)) if seg.eq_ignore_ascii_case("AppxMetadata")
            );
            if rel_str.eq_ignore_ascii_case("[Content_Types].xml")
                || rel_str.eq_ignore_ascii_case("AppxSignature.p7x")
                || rel_str.eq_ignore_ascii_case("AppxBlockMap.xml")
                || first_is_appx_meta
            {
                return None;
            }
            Some(rel.to_path_buf())
        }
        InstallerKind::Squirrel => {
            let mut comps = rel.components();
            if let (Some(Component::Normal(first)), Some(Component::Normal(_tfm))) =
                (comps.next(), comps.next())
                && first.eq_ignore_ascii_case("lib")
            {
                let rest: PathBuf = comps.collect();
                return if rest.as_os_str().is_empty() {
                    None
                } else {
                    Some(rest)
                };
            }
            None
        }
        _ => Some(rel.to_path_buf()),
    }
}

#[cfg(all(test, feature = "installers-https"))]
mod https_tests {
    use super::{GlobalOnlyResolver, validate_https_url, validate_resolved_addrs};
    use std::net::SocketAddr;

    #[test]
    fn url_validation_uses_shared_ssrf_helpers() {
        let bad = [
            "https://127.0.0.1/a",
            "https://169.254.169.254/a",
            "https://[::1]/a",
            "https://[::ffff:10.0.0.1]/a",
            "https://[2001:db8::1]/a",
            "https://localhost/a",
            "https://localhost./a",
            "https://sub.localhost./a",
            "http://example.org/a",
            "https://user:pass@example.org/a",
        ];
        for url in bad {
            let parsed = reqwest::Url::parse(url).unwrap();
            assert!(!validate_https_url(&parsed), "{url} should be rejected");
        }
        for url in ["https://example.org/a", "https://1.1.1.1/a"] {
            let parsed = reqwest::Url::parse(url).unwrap();
            assert!(validate_https_url(&parsed), "{url} should be accepted");
        }
    }

    #[test]
    fn resolved_address_validation_rejects_any_non_global_ip() {
        let public: SocketAddr = "1.1.1.1:443".parse().unwrap();
        assert_eq!(validate_resolved_addrs(vec![public]).unwrap(), vec![public]);
        for blocked in [
            "127.0.0.1:443",
            "10.0.0.1:443",
            "100.64.0.1:443",
            "192.0.2.1:443",
            "240.0.0.1:443",
            "[::1]:443",
            "[2001:db8::1]:443",
            "[fc00::1]:443",
        ] {
            let addr: SocketAddr = blocked.parse().unwrap();
            assert!(
                validate_resolved_addrs(vec![public, addr]).is_err(),
                "{blocked} should be rejected"
            );
        }
        assert!(validate_resolved_addrs(Vec::new()).is_err());
    }

    #[test]
    fn resolver_rejects_localhost_names_without_resolution() {
        let resolver = GlobalOnlyResolver;
        let name: reqwest::dns::Name = "localhost.".parse().unwrap();
        let result = reqwest::dns::Resolve::resolve(&resolver, name);
        let resolved = futures_lite_block_on(result);
        assert!(resolved.is_err());
    }

    fn futures_lite_block_on(
        future: reqwest::dns::Resolving,
    ) -> Result<reqwest::dns::Addrs, Box<dyn std::error::Error + Send + Sync>> {
        // The resolver returns a ready future; this test only polls it once.
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        let mut future = future;
        match std::pin::Pin::as_mut(&mut future).poll(&mut cx) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("test resolver unexpectedly returned a pending future"),
        }
    }
}
