//! Explicit process-based PHP global tool backend via `composer global`.
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::Package;
use serde::Deserialize;

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_os, windows_argument_is_safe,
};

/// Validated Composer package identifier (`vendor/package[:constraint]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComposerPackage {
    name: String,
    constraint: Option<String>,
}

impl ComposerPackage {
    /// Parses `<vendor>/<package>` or `<vendor>/<package>:<version-constraint>`.
    pub fn new(raw: impl Into<String>) -> Result<Self, InvalidComposerPackage> {
        let input = raw.into();
        if input.is_empty()
            || input.len() > 256
            || input.starts_with('-')
            || input.contains("..")
            || input.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(InvalidComposerPackage);
        }
        let (pkg_name, constraint) = match input.split_once(':') {
            Some((n, c)) => (n, Some(c)),
            None => (input.as_str(), None),
        };
        let Some((vendor, pkg)) = pkg_name.split_once('/') else {
            return Err(InvalidComposerPackage);
        };
        if vendor.is_empty()
            || pkg.is_empty()
            || pkg.contains('/')
            || !valid_segment(vendor)
            || !valid_segment(pkg)
        {
            return Err(InvalidComposerPackage);
        }
        if let Some(c) = constraint
            && (c.is_empty()
                || c.chars().any(|ch| "&|<>%!\"`;$!,(){}'*?".contains(ch))
                || !windows_argument_is_safe(c))
        {
            return Err(InvalidComposerPackage);
        }
        Ok(Self {
            name: pkg_name.to_owned(),
            constraint: constraint.map(str::to_owned),
        })
    }

    /// Canonical `vendor/package` name without any version constraint.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Full argument (`vendor/package[:constraint]`).
    pub fn spec(&self) -> String {
        match &self.constraint {
            Some(c) => format!("{}:{c}", self.name),
            None => self.name.clone(),
        }
    }
}

fn valid_segment(seg: &str) -> bool {
    seg.bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
}

/// Invalid [`ComposerPackage`] specification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidComposerPackage;

impl fmt::Display for InvalidComposerPackage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid Composer package (expected vendor/package[:constraint])")
    }
}

impl Error for InvalidComposerPackage {}

/// Failure while invoking `composer`.
#[non_exhaustive]
#[derive(Debug)]
pub enum ComposerError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Invalid or non-JSON `composer` output.
    InvalidOutput(String),
    /// `composer` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for ComposerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "composer process: {err}"),
            Self::InvalidQuery => {
                f.write_str("invalid, empty, flag-like, or unsafe composer query")
            }
            Self::InvalidOutput(msg) => write!(f, "invalid composer output: {msg}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "composer exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for ComposerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::InvalidOutput(_) | Self::CommandFailed { .. } => None,
        }
    }
}

#[derive(Deserialize)]
struct ComposerShowJson {
    #[serde(default)]
    installed: Vec<ComposerInstalledEntry>,
}

#[derive(Deserialize)]
struct ComposerInstalledEntry {
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
}

/// Explicit PHP `composer global` CLI backend.
#[derive(Clone, Debug)]
pub struct Composer {
    executable: PathBuf,
}

impl Default for Composer {
    fn default() -> Self {
        Self::new()
    }
}

impl Composer {
    /// Uses `composer` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("composer")
    }

    /// Uses an explicit `composer` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `composer` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a global PHP tool (`composer global require --no-interaction <spec>`).
    pub fn install(&self, package: &ComposerPackage) -> Result<(), ComposerError> {
        self.install_with_flags(package, std::iter::empty::<&OsStr>())
    }

    /// Installs a global PHP tool with extra CLI flags.
    pub fn install_with_flags<I, S>(
        &self,
        package: &ComposerPackage,
        flags: I,
    ) -> Result<(), ComposerError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let spec = package.spec();
        self.run_global(&["require", "--no-interaction"], flags, &spec)
    }

    /// Removes a global PHP tool (`composer global remove --no-interaction <vendor/name>`).
    pub fn remove(&self, package: &ComposerPackage) -> Result<(), ComposerError> {
        self.remove_with_flags(package, std::iter::empty::<&OsStr>())
    }

    /// Removes a global PHP tool with extra CLI flags.
    pub fn remove_with_flags<I, S>(
        &self,
        package: &ComposerPackage,
        flags: I,
    ) -> Result<(), ComposerError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_global(&["remove", "--no-interaction"], flags, package.name())
    }

    /// Updates a global PHP tool (`composer global update --no-interaction <vendor/name>`).
    pub fn update(&self, package: &ComposerPackage) -> Result<(), ComposerError> {
        self.update_with_flags(package, std::iter::empty::<&OsStr>())
    }

    /// Updates a global PHP tool with extra CLI flags.
    pub fn update_with_flags<I, S>(
        &self,
        package: &ComposerPackage,
        flags: I,
    ) -> Result<(), ComposerError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_global(&["update", "--no-interaction"], flags, package.name())
    }

    /// Lists globally installed packages (`composer global show --format=json --no-interaction`).
    pub fn list(&self) -> Result<Vec<Package>, ComposerError> {
        let output = bound_capture(
            self.command()
                .args(["global", "show", "--format=json", "--no-interaction"])
                .env("COMPOSER_NO_INTERACTION", "1"),
        )
        .map_err(ComposerError::Io)?;
        let stdout = check_capture(output)?;
        if stdout.trim().is_empty() {
            return Ok(Vec::new());
        }
        let parsed: ComposerShowJson = serde_json::from_str(&stdout)
            .map_err(|e| ComposerError::InvalidOutput(e.to_string()))?;
        Ok(parsed
            .installed
            .into_iter()
            .map(|entry| {
                let mut metadata = BTreeMap::new();
                if let Some(desc) = entry.description
                    && !desc.is_empty()
                {
                    metadata.insert("description".to_owned(), desc);
                }
                Package {
                    name: entry.name,
                    version: entry.version,
                    metadata,
                }
            })
            .collect())
    }

    /// Returns true if `package` appears in `composer global show`.
    pub fn is_installed(&self, package: &ComposerPackage) -> Result<bool, ComposerError> {
        Ok(self
            .list()?
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(package.name())))
    }

    /// Searches Packagist (`composer search --no-interaction -- <query>`).
    pub fn search(&self, query: &str) -> Result<Vec<Package>, ComposerError> {
        validate_query(query)?;
        let output = bound_capture(
            self.command()
                .args(["search", "--no-interaction", "--", query])
                .env("COMPOSER_NO_INTERACTION", "1"),
        )
        .map_err(ComposerError::Io)?;
        let stdout = check_capture(output)?;
        let mut pkgs = Vec::new();
        for line in stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut cols = trimmed.splitn(2, char::is_whitespace);
            let Some(name) = cols.next() else {
                continue;
            };
            if !name.contains('/') {
                continue;
            }
            let mut metadata = BTreeMap::new();
            if let Some(desc) = cols.next().map(str::trim)
                && !desc.is_empty()
            {
                metadata.insert("description".to_owned(), desc.to_owned());
            }
            pkgs.push(Package {
                name: name.to_owned(),
                version: String::new(),
                metadata,
            });
        }
        Ok(pkgs)
    }

    fn run_global<I, S>(&self, prefix: &[&str], flags: I, target: &str) -> Result<(), ComposerError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags).map_err(|msg| {
            ComposerError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .arg("global")
                .args(prefix)
                .args(&flags)
                .arg("--")
                .arg(target)
                .env("COMPOSER_NO_INTERACTION", "1"),
        )
        .map_err(ComposerError::Io)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(ComposerError::CommandFailed {
                status: output.status,
                stderr: sanitize_stderr(&output.stderr),
            })
        }
    }
}

fn validate_query(query: &str) -> Result<(), ComposerError> {
    if query.is_empty()
        || query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!,(){}'*?".contains(c))
    {
        return Err(ComposerError::InvalidQuery);
    }
    Ok(())
}

fn check_capture(output: Output) -> Result<String, ComposerError> {
    if !output.status.success() {
        return Err(ComposerError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|e| ComposerError::InvalidOutput(e.to_string()))
}
