//! Explicit process-based Chocolatey v2+ (`choco`) package management backend.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};

use neotales_ospm_core::{
    Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search, Update,
};

/// Failure while invoking Chocolatey.
#[derive(Debug)]
pub enum ChocolateyError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or metacharacter-containing query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// Chocolatey returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for ChocolateyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "choco process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe choco query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported choco query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "choco exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for ChocolateyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit Chocolatey (`choco`) CLI backend (Chocolatey v2+ compatible).
#[derive(Clone, Debug)]
pub struct Chocolatey {
    executable: PathBuf,
    assume_yes: bool,
}

impl Default for Chocolatey {
    fn default() -> Self {
        Self::new()
    }
}

impl Chocolatey {
    /// Uses `choco` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("choco")
    }

    /// Uses an explicit `choco` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            assume_yes: false,
        }
    }

    /// Controls whether `-y` is passed to mutating commands (`install`, `uninstall`, `upgrade`).
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `choco` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn run_pkg_op(&self, verb: &str, package: &PackageName) -> Result<(), ChocolateyError> {
        let mut cmd = self.command();
        cmd.arg(verb).arg(package.as_str());
        if self.assume_yes {
            cmd.arg("-y");
        }
        check(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .output()
                .map_err(ChocolateyError::Io)?,
        )
    }

    fn text_output(&self, args: &[&str]) -> Result<String, ChocolateyError> {
        let output = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(ChocolateyError::Io)?;
        check_capture(output)
    }
}

impl Install for Chocolatey {
    type Error = ChocolateyError;

    fn install(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_pkg_op("install", package)
    }
}

impl Remove for Chocolatey {
    type Error = ChocolateyError;

    fn remove(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_pkg_op("uninstall", package)
    }
}

impl Update for Chocolatey {
    type Error = ChocolateyError;

    fn update(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_pkg_op("upgrade", package)
    }
}

impl List for Chocolatey {
    type Error = ChocolateyError;

    /// Lists installed packages via `choco list -r` (compatible with Chocolatey v2+).
    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        let mut args = vec!["list", "-r"];
        if !query.is_empty() {
            args.push(query);
        }
        let stdout = self.text_output(&args)?;
        Ok(parse_pipe_delimited(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for Chocolatey {
    type Error = ChocolateyError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(package.as_str())))
    }
}

impl Search for Chocolatey {
    type Error = ChocolateyError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        let stdout = self.text_output(&["search", "-r", query])?;
        Ok(parse_pipe_delimited(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

fn reject_extra(options: &QueryOptions) -> Result<(), ChocolateyError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(ChocolateyError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), ChocolateyError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(ChocolateyError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(ChocolateyError::InvalidQuery);
    }
    Ok(())
}

fn parse_pipe_delimited(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((name, ver)) = trimmed.split_once('|') else {
            continue;
        };
        let name = name.trim();
        let ver = ver.trim();
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != ver) {
            continue;
        }
        pkgs.push(Package {
            name: name.to_owned(),
            version: ver.to_owned(),
            metadata: BTreeMap::new(),
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), ChocolateyError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(ChocolateyError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        })
    }
}

fn check_capture(output: Output) -> Result<String, ChocolateyError> {
    if !output.status.success() {
        return Err(ChocolateyError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        });
    }
    String::from_utf8(output.stdout).map_err(|_| ChocolateyError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 choco stdout".to_vec(),
    })
}
