//! Explicit process-based Haskell CLI executable installer (`cabal`).
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Search,
    UpdateSources,
};

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking Haskell `cabal`.
#[non_exhaustive]
#[derive(Debug)]
pub enum CabalError {
    /// Process startup or directory read error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Invalid Hackage version constraint.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `cabal` output was not valid UTF-8.
    InvalidOutput,
    /// `cabal` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for CabalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "cabal process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe cabal query"),
            Self::InvalidVersion => f.write_str("invalid cabal package version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported cabal query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid cabal output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "cabal exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for CabalError {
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

/// Explicit Haskell `cabal` CLI backend.
#[derive(Clone, Debug)]
pub struct Cabal {
    executable: PathBuf,
    install_dir: Option<PathBuf>,
    overwrite_always: bool,
}

impl Default for Cabal {
    fn default() -> Self {
        Self::new()
    }
}

impl Cabal {
    /// Uses `cabal` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("cabal")
    }

    /// Uses an explicit `cabal` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            install_dir: None,
            overwrite_always: false,
        }
    }

    /// Sets an explicit `--installdir` used for `install` and `list`.
    pub fn with_install_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.install_dir = Some(dir.into());
        self
    }

    /// Passes `--overwrite-policy=always` when installing executables.
    pub fn with_overwrite_always(mut self, overwrite_always: bool) -> Self {
        self.overwrite_always = overwrite_always;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Configured `--installdir`, if any.
    pub fn install_dir(&self) -> Option<&Path> {
        self.install_dir.as_deref()
    }

    /// Creates a native `cabal` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a Hackage package pinned to `version` (`cabal install <pkg>-<ver>`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), CabalError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn run_install(&self, spec: &str, options: &ActionOptions) -> Result<(), CabalError> {
        if let Some(key) = options.extra.keys().next() {
            return Err(CabalError::UnsupportedOption(key.clone()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            CabalError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("install");
        if let Some(dir) = &self.install_dir {
            if dir.as_os_str().is_empty() {
                return Err(CabalError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "install_dir must not be empty",
                )));
            }
            cmd = cmd.arg(format!("--installdir={}", dir.display()));
        }
        if self.overwrite_always {
            cmd = cmd.arg("--overwrite-policy=always");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(spec);
        check(bound_status(cmd).map_err(CabalError::Io)?)
    }
}

impl Install for Cabal {
    type Error = CabalError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        let spec = if let Some(version) = &options.version {
            validate_version(version)?;
            format!("{}-{version}", package.as_str())
        } else {
            package.as_str().to_owned()
        };
        self.run_install(&spec, options)
    }
}

impl UpdateSources for Cabal {
    type Error = CabalError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(CabalError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(CabalError::UnsupportedOption("version".into()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            CabalError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(self.command().arg("update").args(&options.flags))
            .map_err(CabalError::Io)?;
        check(output)
    }
}

impl Search for Cabal {
    type Error = CabalError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(CabalError::UnsupportedOption(key.clone()));
        }
        validate_query(query, false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            CabalError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["list", "--simple-output"])
                .args(&options.flags)
                .arg("--")
                .arg(query)
                .env("LC_ALL", "C"),
        )
        .map_err(CabalError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_simple_list(&stdout, options.version.as_deref()))
    }
}

impl List for Cabal {
    type Error = CabalError;

    /// Lists installed binaries inside [`install_dir`](Cabal::install_dir) (or returns empty if unset/missing).
    ///
    /// `QueryOptions::version` is unsupported because the installed binary
    /// listing carries no version metadata.
    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(CabalError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(CabalError::UnsupportedOption("version".into()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            CabalError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        validate_query(query, true)?;
        let Some(dir) = &self.install_dir else {
            return Ok(Vec::new());
        };
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let q_lower = query.trim().to_ascii_lowercase();
        let mut pkgs = Vec::new();
        for entry in fs::read_dir(dir).map_err(CabalError::Io)? {
            let entry = entry.map_err(CabalError::Io)?;
            if entry.path().is_dir() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
                continue;
            }
            pkgs.push(Package {
                name,
                version: String::new(),
                metadata: BTreeMap::new(),
            });
        }
        pkgs.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(pkgs)
    }
}

impl IsInstalled for Cabal {
    type Error = CabalError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}

fn validate_version(version: &str) -> Result<(), CabalError> {
    if version.is_empty()
        || version.len() > 128
        || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return Err(CabalError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), CabalError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(CabalError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(CabalError::InvalidQuery);
    }
    Ok(())
}

fn parse_simple_list(stdout: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(name) = cols.next() else {
            continue;
        };
        let version = cols.next().unwrap_or("").to_owned();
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

fn check(output: Output) -> Result<(), CabalError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(CabalError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, CabalError> {
    if !output.status.success() {
        return Err(CabalError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| CabalError::InvalidOutput)
}
