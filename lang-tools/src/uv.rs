//! Explicit process-based Python CLI tool backend via `uv tool`.
//!
//! Only isolated executable tools (`uv tool`) are in scope; project
//! dependencies (`uv sync` / `uv add`) and Python interpreter management
//! (`uv python`) are intentionally separate.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Update,
};

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking `uv tool`.
#[non_exhaustive]
#[derive(Debug)]
pub enum UvError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Invalid or unsafe Python PEP-440 version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `uv` output was not valid UTF-8.
    InvalidOutput,
    /// `uv` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for UvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "uv process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe uv query"),
            Self::InvalidVersion => f.write_str("invalid uv tool version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported uv query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid uv tool output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "uv exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for UvError {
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

/// Explicit `uv tool` CLI backend.
#[derive(Clone, Debug)]
pub struct UvTool {
    executable: PathBuf,
}

impl Default for UvTool {
    fn default() -> Self {
        Self::new()
    }
}

impl UvTool {
    /// Uses `uv` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("uv")
    }

    /// Uses an explicit `uv` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `uv` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a Python CLI tool pinned to `version` (`uv tool install <pkg>==<version>`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), UvError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn run_tool(&self, subcommand: &str, flags: &[String], target: &str) -> Result<(), UvError> {
        validate_cli_flags_str(flags).map_err(|msg| {
            UvError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .args(["tool", subcommand])
                .args(flags)
                .arg("--")
                .arg(target),
        )
        .map_err(UvError::Io)?;
        check(output)
    }
}

impl Install for UvTool {
    type Error = UvError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(UvError::UnsupportedOption(key.clone()));
        }
        let spec = if let Some(version) = &options.version {
            validate_version(version)?;
            format!("{}=={version}", package.as_str())
        } else {
            package.as_str().to_owned()
        };
        self.run_tool("install", &options.flags, &spec)
    }
}

impl Remove for UvTool {
    type Error = UvError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(UvError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(UvError::UnsupportedOption("version".into()));
        }
        self.run_tool("uninstall", &options.flags, package.as_str())
    }
}

impl Update for UvTool {
    type Error = UvError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(UvError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(UvError::UnsupportedOption("version".into()));
        }
        self.run_tool("upgrade", &options.flags, package.as_str())
    }
}

impl List for UvTool {
    type Error = UvError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(UvError::UnsupportedOption(key.clone()));
        }
        validate_query(query, true)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            UvError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["tool", "list"])
                .args(&options.flags)
                .env("NO_COLOR", "1")
                .env("LC_ALL", "C"),
        )
        .map_err(UvError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_uv_tool_list(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for UvTool {
    type Error = UvError;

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

fn validate_version(version: &str) -> Result<(), UvError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    {
        return Err(UvError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), UvError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(UvError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(UvError::InvalidQuery);
    }
    Ok(())
}

fn parse_uv_tool_list(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut all: Vec<(String, String, Vec<String>)> = Vec::new();

    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            if let Some(last) = all.last_mut()
                && let Some(bin_name) = rest.split_whitespace().next()
            {
                last.2.push(bin_name.to_owned());
            }
            continue;
        }
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let Some(ver_raw) = parts.next() else {
            continue;
        };
        let version = ver_raw.strip_prefix('v').unwrap_or(ver_raw).to_owned();
        all.push((name.to_owned(), version, Vec::new()));
    }

    let mut out = Vec::new();
    for (name, version, cmds) in all {
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if !cmds.is_empty() {
            metadata.insert("commands".to_owned(), cmds.join(", "));
        }
        out.push(Package {
            name,
            version,
            metadata,
        });
    }
    out
}

fn check(output: Output) -> Result<(), UvError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(UvError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, UvError> {
    if !output.status.success() {
        return Err(UvError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| UvError::InvalidOutput)
}
