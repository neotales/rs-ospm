//! Explicit process-based Python CLI tool backend via `pipx`.
//!
//! [`Pipx`] invokes `pipx` directly via `neotales-exec` without a shell and
//! parses `pipx list --json` for installed tool inspection.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Update,
};
use serde_json::Value;

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking `pipx`.
#[non_exhaustive]
#[derive(Debug)]
pub enum PipxError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query or flag.
    InvalidQuery,
    /// Invalid or unsafe Python PEP-440 version string.
    InvalidVersion,
    /// Unsupported `ActionOptions` or `QueryOptions` key/field.
    UnsupportedOption(String),
    /// `pipx` output was not valid UTF-8 or JSON.
    InvalidOutput,
    /// `pipx` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured and sanitized stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for PipxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "pipx process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe pipx query"),
            Self::InvalidVersion => f.write_str("invalid pipx package version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported pipx option: {key}"),
            Self::InvalidOutput => f.write_str("invalid pipx JSON output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "pipx exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for PipxError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery
            | Self::InvalidVersion
            | Self::UnsupportedOption(_)
            | Self::InvalidOutput
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit Python `pipx` CLI backend.
#[derive(Clone, Debug)]
pub struct Pipx {
    executable: PathBuf,
}

impl Default for Pipx {
    fn default() -> Self {
        Self::new()
    }
}

impl Pipx {
    /// Uses `pipx` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("pipx")
    }

    /// Uses an explicit `pipx` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `pipx` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a Python CLI tool pinned to `version` (`pipx install <pkg>==<version>`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), PipxError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn run_subcommand(
        &self,
        subcommand: &str,
        flags: &[String],
        target: &str,
    ) -> Result<(), PipxError> {
        validate_cli_flags_str(flags).map_err(|msg| {
            PipxError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .arg(subcommand)
                .args(flags)
                .args(["--", target]),
        )
        .map_err(PipxError::Io)?;
        check(output)
    }
}

impl Install for Pipx {
    type Error = PipxError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(PipxError::UnsupportedOption(key.clone()));
        }
        let spec = if let Some(version) = &options.version {
            validate_version(version)?;
            format!("{}=={version}", package.as_str())
        } else {
            package.as_str().to_owned()
        };
        self.run_subcommand("install", &options.flags, &spec)
    }
}

impl Remove for Pipx {
    type Error = PipxError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(PipxError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(PipxError::UnsupportedOption("version".to_owned()));
        }
        self.run_subcommand("uninstall", &options.flags, package.as_str())
    }
}

impl Update for Pipx {
    type Error = PipxError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(PipxError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(PipxError::UnsupportedOption("version".to_owned()));
        }
        self.run_subcommand("upgrade", &options.flags, package.as_str())
    }
}

impl List for Pipx {
    type Error = PipxError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(PipxError::UnsupportedOption(key.clone()));
        }
        validate_query(query, true)?;
        validate_version_opt(options.version.as_deref())?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            PipxError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["list", "--json"])
                .args(&options.flags)
                .env("NO_COLOR", "1")
                .env("LC_ALL", "C"),
        )
        .map_err(PipxError::Io)?;
        let stdout = check_capture(output)?;
        parse_pipx_list_json(&stdout, query, options.version.as_deref())
    }
}

impl IsInstalled for Pipx {
    type Error = PipxError;

    /// Compares package names using PEP-503 normalization (`-`/`_`/`.` case-insensitive).
    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let target = normalize_pep503(package.as_str());
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| normalize_pep503(&p.name) == target))
    }
}

fn normalize_pep503(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_dash = false;
    for ch in name.chars() {
        if matches!(ch, '-' | '_' | '.') {
            if !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        }
    }
    out
}

fn validate_version(version: &str) -> Result<(), PipxError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !windows_argument_is_safe(version)
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(PipxError::InvalidVersion);
    }
    Ok(())
}

fn validate_version_opt(version: Option<&str>) -> Result<(), PipxError> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(PipxError::InvalidQuery);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), PipxError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(PipxError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.trim().is_empty()
        || query != query.trim()
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(PipxError::InvalidQuery);
    }
    Ok(())
}

fn parse_pipx_list_json(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
) -> Result<Vec<Package>, PipxError> {
    if stdout.trim().is_empty() {
        return Ok(Vec::new());
    }
    let root: Value = serde_json::from_str(stdout).map_err(|_| PipxError::InvalidOutput)?;
    let root_obj = root.as_object().ok_or(PipxError::InvalidOutput)?;
    let Some(venvs_val) = root_obj.get("venvs") else {
        return Err(PipxError::InvalidOutput);
    };
    if venvs_val.is_null() {
        return Ok(Vec::new());
    }
    let venvs = venvs_val.as_object().ok_or(PipxError::InvalidOutput)?;
    let q_lower = query.trim().to_ascii_lowercase();
    let mut out = Vec::new();

    for (venv_name, venv_val) in venvs {
        let venv_obj = venv_val.as_object().ok_or(PipxError::InvalidOutput)?;
        let main_pkg = venv_obj
            .get("metadata")
            .and_then(Value::as_object)
            .and_then(|meta| meta.get("main_package"))
            .and_then(Value::as_object)
            .ok_or(PipxError::InvalidOutput)?;
        let name = main_pkg
            .get("package")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(venv_name.as_str())
            .to_owned();
        if name.is_empty() {
            return Err(PipxError::InvalidOutput);
        }
        let version = main_pkg
            .get("package_version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if let Some(apps) = main_pkg.get("apps").and_then(Value::as_array) {
            let cmds: Vec<&str> = apps.iter().filter_map(Value::as_str).collect();
            if !cmds.is_empty() {
                metadata.insert("commands".to_owned(), cmds.join(", "));
            }
        }
        out.push(Package {
            name,
            version,
            metadata,
        });
    }
    Ok(out)
}

fn check(output: Output) -> Result<(), PipxError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(PipxError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, PipxError> {
    if !output.status.success() {
        return Err(PipxError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| PipxError::InvalidOutput)
}
