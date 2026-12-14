//! Explicit process-based Swift CLI tool backend via `mint`.
//!
//! Mint identifies packages by GitHub `owner/repo[@version]` rather than
//! flat portable package names, so [`MintPackage`] is used for installation.
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{Package, PackageName};

use crate::{bound_capture, bound_status, sanitize_stderr, validate_cli_flags_os};

/// Validated Mint repository package reference (`owner/repo[@version]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MintPackage {
    spec: String,
}

impl MintPackage {
    /// Validates `owner/repo` or `owner/repo@version`.
    pub fn new(raw: impl Into<String>) -> Result<Self, InvalidMintPackage> {
        let spec = raw.into();
        if spec.is_empty()
            || spec.len() > 256
            || spec.starts_with('-')
            || spec.contains("..")
            || spec.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(InvalidMintPackage);
        }
        let (repo_part, version_part) = match spec.split_once('@') {
            Some((r, v)) => (r, Some(v)),
            None => (spec.as_str(), None),
        };
        let Some((owner, repo)) = repo_part.split_once('/') else {
            return Err(InvalidMintPackage);
        };
        if owner.is_empty()
            || repo.is_empty()
            || repo.contains('/')
            || !valid_slug(owner)
            || !valid_slug(repo)
        {
            return Err(InvalidMintPackage);
        }
        if let Some(ver) = version_part
            && (ver.is_empty()
                || ver.contains('@')
                || !ver
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+')))
        {
            return Err(InvalidMintPackage);
        }
        Ok(Self { spec })
    }

    /// Validated `owner/repo[@version]` argument.
    pub fn as_str(&self) -> &str {
        &self.spec
    }
}

fn valid_slug(seg: &str) -> bool {
    seg.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Invalid [`MintPackage`] identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidMintPackage;

impl fmt::Display for InvalidMintPackage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid Mint package reference (expected owner/repo[@version])")
    }
}

impl Error for InvalidMintPackage {}

/// Failure while invoking `mint`.
#[non_exhaustive]
#[derive(Debug)]
pub enum MintError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// `mint` output was not valid UTF-8.
    InvalidOutput,
    /// `mint` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for MintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "mint process: {err}"),
            Self::InvalidOutput => f.write_str("invalid mint output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "mint exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for MintError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidOutput | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit Swift `mint` CLI backend.
#[derive(Clone, Debug)]
pub struct Mint {
    executable: PathBuf,
}

impl Default for Mint {
    fn default() -> Self {
        Self::new()
    }
}

impl Mint {
    /// Uses `mint` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("mint")
    }

    /// Uses an explicit `mint` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `mint` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs `package` (`mint install <owner/repo[@ver]>`).
    pub fn install(&self, package: &MintPackage) -> Result<(), MintError> {
        self.install_with_flags(package, std::iter::empty::<&OsStr>())
    }

    /// Installs `package` with extra CLI flags.
    pub fn install_with_flags<I, S>(&self, package: &MintPackage, flags: I) -> Result<(), MintError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags).map_err(|msg| {
            MintError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .arg("install")
                .args(&flags)
                .arg("--")
                .arg(package.as_str()),
        )
        .map_err(MintError::Io)?;
        check(output)
    }

    /// Uninstalls a package by name (`mint uninstall <name>`).
    pub fn uninstall(&self, package: &PackageName) -> Result<(), MintError> {
        self.uninstall_with_flags(package, std::iter::empty::<&OsStr>())
    }

    /// Uninstalls a package by name with extra CLI flags.
    pub fn uninstall_with_flags<I, S>(
        &self,
        package: &PackageName,
        flags: I,
    ) -> Result<(), MintError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags).map_err(|msg| {
            MintError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .arg("uninstall")
                .args(&flags)
                .arg("--")
                .arg(package.as_str()),
        )
        .map_err(MintError::Io)?;
        check(output)
    }

    /// Lists installed Mint packages (`mint list`).
    pub fn list(&self) -> Result<Vec<Package>, MintError> {
        let output =
            bound_capture(self.command().arg("list").env("LC_ALL", "C")).map_err(MintError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_mint_list(&stdout))
    }

    /// Checks whether a package or `owner/repo` slug is installed.
    pub fn is_installed(&self, name_or_repo: &str) -> Result<bool, MintError> {
        let target = name_or_repo.trim().to_ascii_lowercase();
        Ok(self.list()?.iter().any(|p| {
            p.name.to_ascii_lowercase() == target
                || p.name
                    .rsplit('/')
                    .next()
                    .is_some_and(|repo| repo.to_ascii_lowercase() == target)
        }))
    }
}

fn parse_mint_list(stdout: &str) -> Vec<Package> {
    let mut pkgs: Vec<(Package, bool)> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Installed packages:") {
            continue;
        }
        if (line.starts_with(char::is_whitespace) || trimmed.starts_with("- "))
            && let Some((last, has_active)) = pkgs.last_mut()
        {
            let rest = trimmed.strip_prefix('-').unwrap_or(trimmed).trim();
            let is_active = rest
                .split_whitespace()
                .any(|tok| tok == "*" || tok.ends_with('*'));
            let ver = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches('*')
                .trim();
            if !ver.is_empty() && ((is_active && !*has_active) || last.version.is_empty()) {
                last.version = ver.to_owned();
                if is_active {
                    *has_active = true;
                }
            }
            continue;
        }
        if let Some((name, version)) = trimmed.split_once('@')
            && !name.trim().is_empty()
            && !version.trim().is_empty()
        {
            pkgs.push((
                Package {
                    name: name.trim().to_owned(),
                    version: version.trim().to_owned(),
                    metadata: BTreeMap::new(),
                },
                false,
            ));
            continue;
        }
        pkgs.push((
            Package {
                name: trimmed.to_owned(),
                version: String::new(),
                metadata: BTreeMap::new(),
            },
            false,
        ));
    }
    pkgs.into_iter().map(|(pkg, _)| pkg).collect()
}

fn check(output: Output) -> Result<(), MintError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(MintError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, MintError> {
    if !output.status.success() {
        return Err(MintError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| MintError::InvalidOutput)
}
