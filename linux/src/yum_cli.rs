//! Explicit process-based Enterprise Linux YUM package management backend.
//!
//! [`Yum`] invokes `yum` directly without a shell or `sudo`. YUM uses
//! `yum update` and `yum list installed` rather than DNF's subcommands.
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::Command;
use neotales_ospm_core::{
    ActionOptions, Install, InstallFile, IsInstalled, List, Package, PackageName, QueryOptions,
    Remove, Search, Update, UpdateSources,
};

use crate::rpm_cli::{self, RpmCliError};
use crate::sanitize_stderr;

/// Failure while invoking YUM.
#[derive(Debug)]
#[non_exhaustive]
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
}

impl From<RpmCliError> for YumError {
    fn from(err: RpmCliError) -> Self {
        match err {
            RpmCliError::Io(e) => Self::Io(e),
            RpmCliError::InvalidQuery => Self::InvalidQuery,
            RpmCliError::UnsupportedOption(k) => Self::UnsupportedOption(k),
            RpmCliError::CommandFailed { status, stderr } => Self::CommandFailed {
                status,
                stderr: sanitize_stderr(&stderr),
            },
        }
    }
}

impl Install for Yum {
    type Error = YumError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_mutating(
            &self.executable,
            "install",
            self.assume_yes,
            options,
            &[package.as_str()],
        )?)
    }
}

impl Remove for Yum {
    type Error = YumError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_mutating(
            &self.executable,
            "remove",
            self.assume_yes,
            options,
            &[package.as_str()],
        )?)
    }
}

impl Update for Yum {
    type Error = YumError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_mutating(
            &self.executable,
            "update",
            self.assume_yes,
            options,
            &[package.as_str()],
        )?)
    }
}

impl UpdateSources for Yum {
    type Error = YumError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_makecache(&self.executable, options)?)
    }
}

impl InstallFile for Yum {
    type Error = YumError;

    fn install_file_with_options(
        &self,
        path: &Path,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_install_file(
            &self.executable,
            self.assume_yes,
            path,
            options,
        )?)
    }
}

impl List for Yum {
    type Error = YumError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        Ok(rpm_cli::list_installed(
            &self.executable,
            &["list", "installed"],
            &["Installed Packages", "Installed packages", "Loaded plugins"],
            query,
            options,
        )?)
    }
}

impl IsInstalled for Yum {
    type Error = YumError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs
            .iter()
            .any(|p| rpm_cli::matches_package_arch(&p.name, package)))
    }
}

impl Search for Yum {
    type Error = YumError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        Ok(rpm_cli::search_packages(
            &self.executable,
            &["===", "Loaded plugins", "Matched"],
            query,
            options,
        )?)
    }
}
