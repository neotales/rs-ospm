//! Explicit process-based Windows `scoop` package management backend.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};

use neotales_ospm_core::{
    Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search, Update,
    UpdateSources,
};

/// Scoop installation scope.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScoopScope {
    /// Current user scoop installation (default).
    #[default]
    User,
    /// Machine-wide scoop installation (`--global`).
    Global,
}

/// Failure while invoking Scoop.
#[derive(Debug)]
pub enum ScoopError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or metacharacter-containing query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// Scoop returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for ScoopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "scoop process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe scoop query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported scoop query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "scoop exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for ScoopError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit `scoop` CLI backend.
#[derive(Clone, Debug)]
pub struct Scoop {
    executable: PathBuf,
    scope: ScoopScope,
}

impl Default for Scoop {
    fn default() -> Self {
        Self::new()
    }
}

impl Scoop {
    /// Uses `scoop` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("scoop")
    }

    /// Uses an explicit `scoop` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            scope: ScoopScope::User,
        }
    }

    /// Sets the target Scoop scope (`User` vs `Global`).
    pub fn with_scope(mut self, scope: ScoopScope) -> Self {
        self.scope = scope;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Configured scope.
    pub fn scope(&self) -> ScoopScope {
        self.scope
    }

    /// Creates a native `scoop` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn run_scoped(&self, verb: &str, package: &PackageName) -> Result<(), ScoopError> {
        let mut cmd = self.command();
        cmd.arg(verb);
        if self.scope == ScoopScope::Global {
            cmd.arg("--global");
        }
        cmd.arg(package.as_str());
        check(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .output()
                .map_err(ScoopError::Io)?,
        )
    }

    fn text_output(&self, args: &[&str]) -> Result<String, ScoopError> {
        let output = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(ScoopError::Io)?;
        check_capture(output)
    }
}

impl Install for Scoop {
    type Error = ScoopError;

    fn install(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_scoped("install", package)
    }
}

impl Remove for Scoop {
    type Error = ScoopError;

    fn remove(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_scoped("uninstall", package)
    }
}

impl Update for Scoop {
    type Error = ScoopError;

    fn update(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_scoped("update", package)
    }
}

impl UpdateSources for Scoop {
    type Error = ScoopError;

    fn update_sources(&self) -> Result<(), Self::Error> {
        let output = self
            .command()
            .arg("update")
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .output()
            .map_err(ScoopError::Io)?;
        check(output)
    }
}

impl List for Scoop {
    type Error = ScoopError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        let mut args = vec!["list"];
        if !query.is_empty() {
            args.push(query);
        }
        let stdout = self.text_output(&args)?;
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
            &["Installed apps:", "Name "],
        ))
    }
}

impl IsInstalled for Scoop {
    type Error = ScoopError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(package.as_str())))
    }
}

impl Search for Scoop {
    type Error = ScoopError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        let stdout = self.text_output(&["search", query])?;
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
            &["Results from", "Name "],
        ))
    }
}

fn reject_extra(options: &QueryOptions) -> Result<(), ScoopError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(ScoopError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), ScoopError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(ScoopError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(ScoopError::InvalidQuery);
    }
    Ok(())
}

fn parse_whitespace_table(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
    skip_prefixes: &[&str],
) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed
                .chars()
                .all(|c| c == '-' || c == '=' || c.is_whitespace())
            || skip_prefixes.iter().any(|p| trimmed.starts_with(p))
        {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(name) = cols.next() else {
            continue;
        };
        let version = cols.next().unwrap_or("").to_owned();
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        pkgs.push(Package {
            name: name.to_owned(),
            version,
            metadata: BTreeMap::new(),
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), ScoopError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(ScoopError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        })
    }
}

fn check_capture(output: Output) -> Result<String, ScoopError> {
    if !output.status.success() {
        return Err(ScoopError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        });
    }
    String::from_utf8(output.stdout).map_err(|_| ScoopError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 scoop stdout".to_vec(),
    })
}
