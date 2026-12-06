//! Explicit process-based Enterprise Linux YUM package management backend.
//!
//! [`Yum`] invokes `yum` directly without a shell or `sudo`. YUM uses
//! `yum update` and `yum list installed` rather than DNF's subcommands.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};

use neotales_ospm_core::{
    Install, InstallFile, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update, UpdateSources,
};

/// Failure while invoking YUM.
#[derive(Debug)]
pub enum YumError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// YUM returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for YumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "yum process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe yum query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported yum query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "yum exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for YumError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit `yum` CLI backend.
#[derive(Clone, Debug)]
pub struct Yum {
    executable: PathBuf,
    assume_yes: bool,
}

impl Default for Yum {
    fn default() -> Self {
        Self::new()
    }
}

impl Yum {
    /// Uses `yum` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("yum")
    }

    /// Uses an explicit `yum` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            assume_yes: false,
        }
    }

    /// Controls whether `-y` is passed on mutating operations (`install`, `remove`, `update`).
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `yum` [`Command`] for custom operations not wrapped by traits.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn run_mutating(&self, args: &[&str]) -> Result<(), YumError> {
        let mut cmd = self.command();
        cmd.arg(args[0]);
        if self.assume_yes {
            cmd.arg("-y");
        }
        cmd.args(&args[1..]);
        check(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .output()
                .map_err(YumError::Io)?,
        )
    }

    fn text_output(&self, args: &[&str]) -> Result<String, YumError> {
        let output = self
            .command()
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(YumError::Io)?;
        check_capture(output)
    }
}

impl Install for Yum {
    type Error = YumError;

    fn install(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_mutating(&["install", package.as_str()])
    }
}

impl Remove for Yum {
    type Error = YumError;

    fn remove(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_mutating(&["remove", package.as_str()])
    }
}

impl Update for Yum {
    type Error = YumError;

    fn update(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.run_mutating(&["update", package.as_str()])
    }
}

impl UpdateSources for Yum {
    type Error = YumError;

    fn update_sources(&self) -> Result<(), Self::Error> {
        let output = self
            .command()
            .arg("makecache")
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .output()
            .map_err(YumError::Io)?;
        check(output)
    }
}

impl InstallFile for Yum {
    type Error = YumError;

    fn install_file(&self, path: &Path) -> Result<(), Self::Error> {
        let abs = std::fs::canonicalize(path).map_err(YumError::Io)?;
        let mut cmd = self.command();
        cmd.arg("install");
        if self.assume_yes {
            cmd.arg("-y");
        }
        cmd.arg(abs);
        check(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .output()
                .map_err(YumError::Io)?,
        )
    }
}

impl List for Yum {
    type Error = YumError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        let mut args = vec!["list", "installed"];
        if !query.is_empty() {
            args.push(query);
        }
        let stdout = match self.text_output(&args) {
            Ok(out) => out,
            Err(YumError::CommandFailed { stderr, .. })
                if String::from_utf8_lossy(&stderr)
                    .to_ascii_lowercase()
                    .contains("no matching") =>
            {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
            true,
            &["Installed Packages", "Installed packages", "Loaded plugins"],
        ))
    }
}

impl IsInstalled for Yum {
    type Error = YumError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| {
            p.name == package.as_str() || p.name.starts_with(&format!("{}.", package.as_str()))
        }))
    }
}

impl Search for Yum {
    type Error = YumError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        let stdout = self.text_output(&["search", query])?;
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
            false,
            &["===", "Loaded plugins", "Matched"],
        ))
    }
}

fn reject_extra(options: &QueryOptions) -> Result<(), YumError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(YumError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), YumError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(YumError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(YumError::InvalidQuery);
    }
    Ok(())
}

fn parse_whitespace_table(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
    has_version_col: bool,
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
        let version = if has_version_col {
            cols.next().unwrap_or("").to_owned()
        } else {
            String::new()
        };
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

fn check(output: Output) -> Result<(), YumError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(YumError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        })
    }
}

fn check_capture(output: Output) -> Result<String, YumError> {
    if !output.status.success() {
        return Err(YumError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        });
    }
    String::from_utf8(output.stdout).map_err(|_| YumError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 yum stdout".to_vec(),
    })
}
