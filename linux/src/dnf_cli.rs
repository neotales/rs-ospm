//! Explicit process-based Fedora/RHEL DNF package management backend.
//!
//! [`Dnf`] invokes `dnf` directly without invoking a shell or `sudo`.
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

/// Failure while invoking DNF.
#[derive(Debug)]
#[non_exhaustive]
pub enum DnfError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// DNF returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for DnfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "dnf process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe dnf query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported dnf query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "dnf exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for DnfError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit `dnf` CLI backend.
#[derive(Clone, Debug)]
pub struct Dnf {
    executable: PathBuf,
    assume_yes: bool,
}

impl Default for Dnf {
    fn default() -> Self {
        Self::new()
    }
}

impl Dnf {
    /// Uses `dnf` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("dnf")
    }

    /// Uses an explicit `dnf` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            assume_yes: false,
        }
    }

    /// Controls whether `-y` is passed on mutating operations (`install`, `remove`, `upgrade`).
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `dnf` [`Command`] for custom operations not wrapped by traits.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }
}

impl From<RpmCliError> for DnfError {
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

impl Install for Dnf {
    type Error = DnfError;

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

impl Remove for Dnf {
    type Error = DnfError;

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

impl Update for Dnf {
    type Error = DnfError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_mutating(
            &self.executable,
            "upgrade",
            self.assume_yes,
            options,
            &[package.as_str()],
        )?)
    }
}

impl UpdateSources for Dnf {
    type Error = DnfError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        Ok(rpm_cli::run_makecache(&self.executable, options)?)
    }
}

impl InstallFile for Dnf {
    type Error = DnfError;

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

impl List for Dnf {
    type Error = DnfError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        Ok(rpm_cli::list_installed(
            &self.executable,
            &["list", "--installed"],
            &["Installed Packages", "Installed packages", "Updating"],
            query,
            options,
        )?)
    }
}

impl IsInstalled for Dnf {
    type Error = DnfError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs
            .iter()
            .any(|p| rpm_cli::matches_package_arch(&p.name, package)))
    }
}

impl Search for Dnf {
    type Error = DnfError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        Ok(rpm_cli::search_packages(
            &self.executable,
            &["===", "Updating", "Matched"],
            query,
            options,
        )?)
    }
}
