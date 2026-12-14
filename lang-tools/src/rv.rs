//! Explicit process-based Spinel Cooperative Ruby tool backend (`rv tool`).
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove,
};
use serde_json::Value;

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking Spinel `rv tool`.
#[non_exhaustive]
#[derive(Debug)]
pub enum RvError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Invalid or unsafe gem version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `rv` output was not valid UTF-8.
    InvalidOutput,
    /// `rv` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for RvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "rv process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe rv query"),
            Self::InvalidVersion => f.write_str("invalid rv tool version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported rv query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid rv tool output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "rv exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for RvError {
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

/// Explicit Spinel `rv tool` CLI backend.
#[derive(Clone, Debug)]
pub struct RvTool {
    executable: PathBuf,
}

impl Default for RvTool {
    fn default() -> Self {
        Self::new()
    }
}

impl RvTool {
    /// Uses `rv` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("rv")
    }

    /// Uses an explicit `rv` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `rv` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a Ruby gem CLI tool pinned to `version` (`rv tool install <gem>@<version>`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), RvError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn run_tool(&self, args: &[&str], flags: &[String], target: &str) -> Result<(), RvError> {
        validate_cli_flags_str(flags).map_err(|msg| {
            RvError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .arg("tool")
                .args(args)
                .args(flags)
                .arg("--")
                .arg(target),
        )
        .map_err(RvError::Io)?;
        check(output)
    }
}

impl Install for RvTool {
    type Error = RvError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(RvError::UnsupportedOption(key.clone()));
        }
        let spec = if let Some(version) = &options.version {
            validate_version(version)?;
            format!("{}@{version}", package.as_str())
        } else {
            package.as_str().to_owned()
        };
        self.run_tool(&["install"], &options.flags, &spec)
    }
}

impl Remove for RvTool {
    type Error = RvError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(RvError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(RvError::UnsupportedOption("version".into()));
        }
        self.run_tool(&["uninstall"], &options.flags, package.as_str())
    }
}

impl List for RvTool {
    type Error = RvError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(RvError::UnsupportedOption(key.clone()));
        }
        validate_query(query, true)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            RvError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["tool", "list", "--format", "json"])
                .args(&options.flags)
                .env("NO_COLOR", "1")
                .env("LC_ALL", "C"),
        )
        .map_err(RvError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_rv_tool_list(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for RvTool {
    type Error = RvError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}

fn validate_version(version: &str) -> Result<(), RvError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(RvError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), RvError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(RvError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(RvError::InvalidQuery);
    }
    Ok(())
}

fn parse_rv_tool_list(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let trimmed_doc = stdout.trim();
    if (trimmed_doc.starts_with('[') || trimmed_doc.starts_with('{'))
        && let Ok(val) = serde_json::from_str::<Value>(trimmed_doc)
    {
        let items_slice = match &val {
            Value::Array(arr) => Some(arr.as_slice()),
            Value::Object(map) => map
                .get("tools")
                .and_then(Value::as_array)
                .map(Vec::as_slice),
            _ => None,
        };
        if let Some(items) = items_slice {
            let mut pkgs = Vec::new();
            for item in items {
                let Some(name) = item
                    .get("gem_name")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let version = item
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                push_filtered(&mut pkgs, name, version, &q_lower, wanted_ver);
            }
            return pkgs;
        }
    }

    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("No tools installed")
            || trimmed.starts_with('┌')
            || trimmed.starts_with('├')
            || trimmed.starts_with('└')
        {
            continue;
        }
        let (name, version) = if trimmed.starts_with('│') {
            let cols: Vec<&str> = trimmed
                .trim_matches('│')
                .split('│')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            let Some(&n) = cols.first() else {
                continue;
            };
            if n == "gem_name" || n == "name" {
                continue;
            }
            (n, cols.get(1).copied().unwrap_or(""))
        } else if let Some((n, v)) = trimmed.split_once('@') {
            (n.trim(), v.split_whitespace().next().unwrap_or("").trim())
        } else {
            let mut cols = trimmed.split_whitespace();
            let Some(n) = cols.next() else {
                continue;
            };
            let raw_ver = cols.next().unwrap_or("");
            (
                n,
                raw_ver
                    .trim_matches(|c| matches!(c, '(' | ')' | ','))
                    .strip_prefix('v')
                    .unwrap_or_else(|| raw_ver.trim_matches(|c| matches!(c, '(' | ')' | ','))),
            )
        };
        push_filtered(&mut pkgs, name, version, &q_lower, wanted_ver);
    }
    pkgs
}

fn push_filtered(
    pkgs: &mut Vec<Package>,
    name: &str,
    version: &str,
    q_lower: &str,
    wanted_ver: Option<&str>,
) {
    if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(q_lower) {
        return;
    }
    if wanted_ver.is_some_and(|w| w != version) {
        return;
    }
    pkgs.push(Package {
        name: name.to_owned(),
        version: version.to_owned(),
        metadata: BTreeMap::new(),
    });
}

fn check(output: Output) -> Result<(), RvError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(RvError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, RvError> {
    if !output.status.success() {
        return Err(RvError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| RvError::InvalidOutput)
}
