//! Explicit process-based Alpine Linux `apk` package management backend.
//!
//! [`Apk`] invokes `apk` directly without a shell or implicit `sudo`
//! escalation.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::Command;
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update, UpdateSources,
};

use crate::{
    bound_capture, bound_status, check, check_capture, exec_err_to_io, reject_action_extra,
    reject_extra, validate_flags, validate_query, validate_version_opt,
};

/// Failure while invoking `apk`.
#[derive(Debug)]
#[non_exhaustive]
pub enum ApkError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query or flag.
    InvalidQuery,
    /// Unsupported `ActionOptions` or `QueryOptions` key/field.
    UnsupportedOption(String),
    /// `apk` returned an unsuccessful exit status.
    CommandFailed {
        /// Process exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for ApkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "apk process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe apk query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported apk option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "apk exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for ApkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit Alpine `apk` CLI backend.
#[derive(Clone, Debug)]
pub struct Apk {
    executable: PathBuf,
}

impl Default for Apk {
    fn default() -> Self {
        Self::new()
    }
}

impl Apk {
    /// Uses `apk` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("apk")
    }

    /// Uses an explicit `apk` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `apk` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Upgrades all installed packages (`apk upgrade`).
    pub fn upgrade_all(&self) -> Result<(), ApkError> {
        self.upgrade_all_with_options(&ActionOptions::default())
    }

    /// Upgrades all installed packages with explicit options (`apk upgrade [flags...]`).
    pub fn upgrade_all_with_options(&self, options: &ActionOptions) -> Result<(), ApkError> {
        self.run_mutating("upgrade", None, options)
    }

    fn run_mutating(
        &self,
        verb: &str,
        package: Option<&PackageName>,
        options: &ActionOptions,
    ) -> Result<(), ApkError> {
        reject_action_extra(options, ApkError::UnsupportedOption)?;
        validate_flags(&options.flags, || ApkError::InvalidQuery)?;
        let mut cmd = self.command().arg(verb).args(&options.flags);
        if let Some(pkg) = package {
            cmd = cmd.args(["--", pkg.as_str()]);
        }
        let output = bound_status(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| ApkError::Io(exec_err_to_io(err)))?;
        check(output, |status, stderr| ApkError::CommandFailed {
            status,
            stderr,
        })
    }
}

impl Install for Apk {
    type Error = ApkError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("add", Some(package), options)
    }
}

impl Remove for Apk {
    type Error = ApkError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("del", Some(package), options)
    }
}

impl Update for Apk {
    type Error = ApkError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("upgrade", Some(package), options)
    }
}

impl UpdateSources for Apk {
    type Error = ApkError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        self.run_mutating("update", None, options)
    }
}

impl List for Apk {
    type Error = ApkError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options, ApkError::UnsupportedOption)?;
        validate_query(query, true, || ApkError::InvalidQuery)?;
        validate_version_opt(options.version.as_deref(), || ApkError::InvalidQuery)?;
        validate_flags(&options.flags, || ApkError::InvalidQuery)?;
        let output = bound_capture(
            self.command()
                .args(["info", "-v"])
                .args(&options.flags)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| ApkError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(
            output,
            |status, stderr| ApkError::CommandFailed { status, stderr },
            |status| ApkError::CommandFailed {
                status,
                stderr: b"non-UTF-8 apk stdout".to_vec(),
            },
        )?;
        Ok(parse_apk_list(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for Apk {
    type Error = ApkError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| p.name == package.as_str()))
    }
}

impl Search for Apk {
    type Error = ApkError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options, ApkError::UnsupportedOption)?;
        validate_query(query, false, || ApkError::InvalidQuery)?;
        validate_version_opt(options.version.as_deref(), || ApkError::InvalidQuery)?;
        validate_flags(&options.flags, || ApkError::InvalidQuery)?;
        let output = bound_capture(
            self.command()
                .args(["search", "-v"])
                .args(&options.flags)
                .args(["--", query])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| ApkError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(
            output,
            |status, stderr| ApkError::CommandFailed { status, stderr },
            |status| ApkError::CommandFailed {
                status,
                stderr: b"non-UTF-8 apk stdout".to_vec(),
            },
        )?;
        Ok(parse_apk_search(&stdout, query, options.version.as_deref()))
    }
}

fn is_apk_revision(seg: &str) -> bool {
    seg.strip_prefix('r')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn split_apk_name_version(pkg_ver: &str) -> (String, String) {
    if let Some((prefix, rev)) = pkg_ver.rsplit_once('-')
        && is_apk_revision(rev)
        && let Some((name, ver)) = prefix.rsplit_once('-')
        && !name.is_empty()
        && !ver.is_empty()
    {
        return (name.to_owned(), format!("{ver}-{rev}"));
    }
    match pkg_ver.rsplit_once('-') {
        Some((name, ver)) if !name.is_empty() && !ver.is_empty() => {
            (name.to_owned(), ver.to_owned())
        }
        _ => (pkg_ver.to_owned(), String::new()),
    }
}

fn parse_apk_list(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("WARNING:") {
            continue;
        }
        let Some(pkg_ver) = trimmed.split_whitespace().next() else {
            continue;
        };
        let (name, version) = split_apk_name_version(pkg_ver);
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        pkgs.push(Package {
            name,
            version,
            metadata: BTreeMap::new(),
        });
    }
    pkgs
}

fn parse_apk_search(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("WARNING:") {
            continue;
        }
        let (pkg_ver, desc) = match trimmed.split_once(" - ") {
            Some((pv, d)) => (pv.trim(), Some(d.trim())),
            None => (trimmed.split_whitespace().next().unwrap_or(""), None),
        };
        if pkg_ver.is_empty() {
            continue;
        }
        let (name, version) = split_apk_name_version(pkg_ver);
        let matches_query = q_lower.is_empty()
            || name.to_ascii_lowercase().contains(&q_lower)
            || desc.is_some_and(|d| d.to_ascii_lowercase().contains(&q_lower));
        if !matches_query {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if let Some(d) = desc
            && !d.is_empty()
        {
            metadata.insert("description".to_owned(), d.to_owned());
        }
        pkgs.push(Package {
            name,
            version,
            metadata,
        });
    }
    pkgs
}
