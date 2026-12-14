//! Explicit process-based NetBSD `pkgin` binary package management backend.
//!
//! [`Pkgin`] invokes `pkgin` directly via `neotales-exec` without a shell or
//! implicit `sudo` escalation.
//!
//! The portable [`Update`](neotales_ospm_core::Update) trait is intentionally
//! not implemented:
//! upstream NetBSD `pkgin upgrade <pkg>` ignores `<pkg>` and upgrades the
//! entire system, so a single-package update cannot be expressed through this
//! backend. Use [`Pkgin::upgrade_all`] or [`Pkgin::full_upgrade`] for explicit
//! bulk upgrades instead.
//!
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    UpdateSources,
};

use crate::{bound_capture, bound_status, exec_err_to_io, sanitize_stderr, validate_cli_flags};

/// Failure while invoking `pkgin`.
#[non_exhaustive]
#[derive(Debug)]
pub enum PkginError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query or flag.
    InvalidQuery,
    /// Unsupported `ActionOptions` or `QueryOptions` key/field.
    UnsupportedOption(String),
    /// `pkgin` returned an unsuccessful exit status.
    CommandFailed {
        /// Process exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for PkginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "pkgin process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe pkgin query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported pkgin option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "pkgin exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for PkginError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit NetBSD `pkgin` CLI backend.
///
/// [`Update`](neotales_ospm_core::Update) is not implemented because upstream
/// `pkgin upgrade <pkg>` ignores the package argument and upgrades the entire
/// system; use [`Pkgin::upgrade_all`] or [`Pkgin::full_upgrade`] explicitly.
#[derive(Clone, Debug)]
pub struct Pkgin {
    executable: PathBuf,
    assume_yes: bool,
}

impl Default for Pkgin {
    fn default() -> Self {
        Self::new()
    }
}

impl Pkgin {
    /// Uses `pkgin` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("pkgin")
    }

    /// Uses an explicit `pkgin` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            assume_yes: false,
        }
    }

    /// Controls whether `-y` is passed on mutating operations (`install`, `remove`, `upgrade`, `full-upgrade`, `update`).
    ///
    /// Defaults to `false`.
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `pkgin` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Upgrades all main packages (`pkgin upgrade`). This is a bulk full-system
    /// operation, not a single-package upgrade.
    pub fn upgrade_all(&self) -> Result<(), PkginError> {
        self.upgrade_all_with_options(&ActionOptions::default())
    }

    /// Upgrades all main packages with explicit options (`pkgin [flags...] upgrade`).
    ///
    /// This is a bulk full-system operation; upstream `pkgin upgrade` ignores
    /// package operands, so this backend does not implement the per-package
    /// `Update` trait.
    pub fn upgrade_all_with_options(&self, options: &ActionOptions) -> Result<(), PkginError> {
        self.run_mutating("upgrade", None, options)
    }

    /// Performs a full upgrade of all installed packages (`pkgin full-upgrade`).
    pub fn full_upgrade(&self) -> Result<(), PkginError> {
        self.full_upgrade_with_options(&ActionOptions::default())
    }

    /// Performs a full upgrade of all installed packages with explicit options (`pkgin [flags...] full-upgrade`).
    pub fn full_upgrade_with_options(&self, options: &ActionOptions) -> Result<(), PkginError> {
        self.run_mutating("full-upgrade", None, options)
    }

    fn run_mutating(
        &self,
        subcommand: &str,
        package: Option<&PackageName>,
        options: &ActionOptions,
    ) -> Result<(), PkginError> {
        reject_action_extra(options)?;
        validate_flags(&options.flags)?;
        let mut cmd = self.command();
        if self.assume_yes {
            cmd = cmd.arg("-y");
        }
        cmd = cmd.args(&options.flags).arg(subcommand);
        if let Some(pkg) = package {
            cmd = cmd.arg(pkg.as_str());
        }
        let output = bound_status(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| PkginError::Io(exec_err_to_io(err)))?;
        check(output)
    }
}

impl Install for Pkgin {
    type Error = PkginError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("install", Some(package), options)
    }
}

impl Remove for Pkgin {
    type Error = PkginError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("remove", Some(package), options)
    }
}

impl UpdateSources for Pkgin {
    type Error = PkginError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        self.run_mutating("update", None, options)
    }
}

impl List for Pkgin {
    type Error = PkginError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = bound_capture(
            self.command()
                .args(&options.flags)
                .arg("list")
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| PkginError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        Ok(parse_pkgin_list(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for Pkgin {
    type Error = PkginError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| p.name == package.as_str()))
    }
}

impl Search for Pkgin {
    type Error = PkginError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = bound_capture(
            self.command()
                .args(&options.flags)
                .arg("search")
                .arg(query)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| PkginError::Io(exec_err_to_io(err)))?;
        if !output.status.success() {
            let err_lower = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
            let out_lower = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if err_lower.contains("no results") || out_lower.contains("no results") {
                return Ok(Vec::new());
            }
        }
        let stdout = check_capture(output)?;
        Ok(parse_pkgin_search(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

fn validate_flags(flags: &[String]) -> Result<(), PkginError> {
    if !validate_cli_flags(flags)
        || flags.iter().any(|f| {
            !f.starts_with('-')
                || f == "-"
                || f == "--"
                || f != f.trim()
                || f.chars()
                    .any(|c| c.is_whitespace() || "&|<>^%!\"".contains(c))
        })
    {
        return Err(PkginError::InvalidQuery);
    }
    Ok(())
}

fn validate_version_opt(version: Option<&str>) -> Result<(), PkginError> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(PkginError::InvalidQuery);
    }
    Ok(())
}

fn reject_extra(options: &QueryOptions) -> Result<(), PkginError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(PkginError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), PkginError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(PkginError::UnsupportedOption(key.clone()));
    }
    if options.version.is_some() {
        return Err(PkginError::UnsupportedOption("version".to_owned()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), PkginError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(PkginError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.trim().is_empty()
        || query != query.trim()
        || query == "."
        || query == ".."
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(PkginError::InvalidQuery);
    }
    Ok(())
}

fn split_name_version(pkg_ver: &str) -> (String, String) {
    match pkg_ver.rsplit_once('-') {
        Some((name, ver)) if !name.is_empty() && !ver.is_empty() => {
            (name.to_owned(), ver.to_owned())
        }
        _ => (pkg_ver.to_owned(), String::new()),
    }
}

fn parse_pkgin_list(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (pkg_ver, desc) = split_first_token(trimmed);
        if pkg_ver.is_empty() {
            continue;
        }
        let (name, version) = split_name_version(pkg_ver);
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if !desc.is_empty() {
            metadata.insert("description".to_owned(), desc.to_owned());
        }
        pkgs.push(Package {
            name,
            version,
            metadata,
        });
    }
    pkgs
}

fn parse_pkgin_search(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("=:")
            || trimmed.starts_with("<:")
            || trimmed.starts_with(">:")
            || trimmed.starts_with("No results")
        {
            continue;
        }
        let (pkg_ver, rest) = split_first_token(trimmed);
        if pkg_ver.is_empty() {
            continue;
        }
        let (name, version) = split_name_version(pkg_ver);
        let desc = match split_first_token(rest) {
            ("=" | "<" | ">", after_marker) => after_marker,
            _ => rest,
        };
        let matches_query = q_lower.is_empty()
            || name.to_ascii_lowercase().contains(&q_lower)
            || desc.to_ascii_lowercase().contains(&q_lower);
        if !matches_query {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if !desc.is_empty() {
            metadata.insert("description".to_owned(), desc.to_owned());
        }
        pkgs.push(Package {
            name,
            version,
            metadata,
        });
    }
    pkgs
}

fn split_first_token(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    match s.find(char::is_whitespace) {
        Some(idx) => (&s[..idx], s[idx..].trim_start()),
        None => (s, ""),
    }
}

fn check(output: Output) -> Result<(), PkginError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(PkginError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, PkginError> {
    if !output.status.success() {
        return Err(PkginError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| PkginError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 pkgin stdout".to_vec(),
    })
}
