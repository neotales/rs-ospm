//! Explicit process-based Elixir Hex escript installer backend (`mix escript`).
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove,
};

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking `mix escript`.
#[non_exhaustive]
#[derive(Debug)]
pub enum MixError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Invalid Hex package version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `mix` output was not valid UTF-8.
    InvalidOutput,
    /// `mix` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for MixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "mix process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe mix query"),
            Self::InvalidVersion => f.write_str("invalid Elixir Hex package version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported mix query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid mix output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "mix exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for MixError {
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

/// Explicit Elixir `mix escript` CLI backend.
#[derive(Clone, Debug)]
pub struct MixEscript {
    executable: PathBuf,
    force: bool,
}

impl Default for MixEscript {
    fn default() -> Self {
        Self::new()
    }
}

impl MixEscript {
    /// Uses `mix` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("mix")
    }

    /// Uses an explicit `mix` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            force: false,
        }
    }

    /// Controls whether `--force` is passed to `escript.install` / `escript.uninstall`.
    pub fn with_force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `mix` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs an Elixir escript pinned to `version` (`mix escript.install hex <pkg> <ver> [--force]`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), MixError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }
}

impl Install for MixEscript {
    type Error = MixError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(MixError::UnsupportedOption(key.clone()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            MixError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().args(["escript.install", "hex"]);
        if self.force {
            cmd = cmd.arg("--force");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(package.as_str());
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.arg(version);
        }
        check(bound_status(cmd).map_err(MixError::Io)?)
    }
}

impl Remove for MixEscript {
    type Error = MixError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(MixError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(MixError::UnsupportedOption("version".into()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            MixError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("escript.uninstall");
        if self.force {
            cmd = cmd.arg("--force");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(package.as_str());
        check(bound_status(cmd).map_err(MixError::Io)?)
    }
}

impl List for MixEscript {
    type Error = MixError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(MixError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(MixError::UnsupportedOption("version".into()));
        }
        validate_query(query, true)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            MixError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .arg("escript")
                .args(&options.flags)
                .env("LC_ALL", "C"),
        )
        .map_err(MixError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_escript_list(&stdout, query))
    }
}

impl IsInstalled for MixEscript {
    type Error = MixError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}

fn validate_version(version: &str) -> Result<(), MixError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return Err(MixError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), MixError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(MixError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(MixError::InvalidQuery);
    }
    Ok(())
}

fn parse_escript_list(stdout: &str, query: &str) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some(name) = trimmed.strip_prefix("* ") else {
            continue;
        };
        let clean = name.trim();
        if clean.is_empty() {
            continue;
        }
        if !q_lower.is_empty() && !clean.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        pkgs.push(Package {
            name: clean.to_owned(),
            version: String::new(),
            metadata: BTreeMap::new(),
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), MixError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(MixError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, MixError> {
    if !output.status.success() {
        return Err(MixError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| MixError::InvalidOutput)
}
