//! Explicit process-based openSUSE/SUSE `zypper` package management backend.
//!
//! [`Zypper`] invokes `zypper` directly without a shell or implicit `sudo`
//! escalation.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update, UpdateSources,
};

use crate::{bound_capture, bound_status, exec_err_to_io, sanitize_stderr, validate_cli_flags};

const ZYPPER_EXIT_INF_CAP_NOT_FOUND: i32 = 104;

/// Failure while invoking `zypper`.
#[derive(Debug)]
pub enum ZypperError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query or flag.
    InvalidQuery,
    /// Unsupported `ActionOptions` or `QueryOptions` key/field.
    UnsupportedOption(String),
    /// `zypper` returned an unsuccessful exit status.
    CommandFailed {
        /// Process exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for ZypperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "zypper process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe zypper query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported zypper option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "zypper exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for ZypperError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit openSUSE `zypper` CLI backend.
#[derive(Clone, Debug)]
pub struct Zypper {
    executable: PathBuf,
    non_interactive: bool,
}

impl Default for Zypper {
    fn default() -> Self {
        Self::new()
    }
}

impl Zypper {
    /// Uses `zypper` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("zypper")
    }

    /// Uses an explicit `zypper` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            non_interactive: false,
        }
    }

    /// Controls whether `--non-interactive` is passed to `zypper`.
    pub fn with_non_interactive(mut self, non_interactive: bool) -> Self {
        self.non_interactive = non_interactive;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `zypper` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn base_command(&self) -> Command {
        let mut cmd = self.command();
        if self.non_interactive {
            cmd = cmd.arg("--non-interactive");
        }
        cmd
    }

    fn run_mutating(
        &self,
        verb: &str,
        package: Option<&PackageName>,
        options: &ActionOptions,
    ) -> Result<(), ZypperError> {
        reject_action_extra(options)?;
        validate_flags(&options.flags)?;
        let mut cmd = self.base_command().arg(verb).args(&options.flags);
        if let Some(pkg) = package {
            cmd = cmd.args(["--", pkg.as_str()]);
        }
        let output = bound_status(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| ZypperError::Io(exec_err_to_io(err)))?;
        check(output)
    }
}

impl Install for Zypper {
    type Error = ZypperError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("install", Some(package), options)
    }
}

impl Remove for Zypper {
    type Error = ZypperError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("remove", Some(package), options)
    }
}

impl Update for Zypper {
    type Error = ZypperError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("update", Some(package), options)
    }
}

impl UpdateSources for Zypper {
    type Error = ZypperError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        self.run_mutating("refresh", None, options)
    }
}

impl List for Zypper {
    type Error = ZypperError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = bound_capture(
            self.base_command()
                .args(["packages", "--installed-only"])
                .args(&options.flags)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| ZypperError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        Ok(parse_zypper_packages(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for Zypper {
    type Error = ZypperError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| p.name == package.as_str()))
    }
}

impl Search for Zypper {
    type Error = ZypperError;

    /// Searches packages via `zypper search`.
    ///
    /// Default `zypper search` output has 4 columns (`S | Name | Summary | Type`)
    /// without a version column. When `options.version` is set (or `-s`/`--details`
    /// is passed in `options.flags`), `-s` is passed so `zypper` emits the
    /// detailed table (`S | Name | Type | Version | Arch | Repository`, which
    /// omits the `Summary` description column) for exact version filtering.
    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let mut cmd = self.base_command().arg("search");
        if options.version.is_some() && !options.flags.iter().any(|f| f == "-s" || f == "--details")
        {
            cmd = cmd.arg("-s");
        }
        let output = bound_capture(
            cmd.args(&options.flags)
                .args(["--", query])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| ZypperError::Io(exec_err_to_io(err)))?;
        if output.status.code() == Some(ZYPPER_EXIT_INF_CAP_NOT_FOUND) {
            return Ok(Vec::new());
        }
        let stdout = check_capture(output)?;
        Ok(parse_zypper_search(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

fn validate_flags(flags: &[String]) -> Result<(), ZypperError> {
    if !validate_cli_flags(flags)
        || flags
            .iter()
            .any(|f| f.chars().any(|c| "&|<>^%!\"".contains(c)))
    {
        return Err(ZypperError::InvalidQuery);
    }
    Ok(())
}

fn validate_version_opt(version: Option<&str>) -> Result<(), ZypperError> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(ZypperError::InvalidQuery);
    }
    Ok(())
}

fn reject_extra(options: &QueryOptions) -> Result<(), ZypperError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(ZypperError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), ZypperError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(ZypperError::UnsupportedOption(key.clone()));
    }
    if options.version.is_some() {
        return Err(ZypperError::UnsupportedOption("version".to_owned()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), ZypperError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(ZypperError::InvalidQuery)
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
        return Err(ZypperError::InvalidQuery);
    }
    Ok(())
}

fn is_table_chrome(cols: &[&str]) -> bool {
    let first = cols[0];
    first == "S"
        || first == "Status"
        || (!first.is_empty() && first.chars().all(|c| c == '-' || c == '+'))
        || (cols.len() > 1 && cols[1] == "Name")
}

fn parse_zypper_packages(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        if !line.contains('|') {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.len() < 4 || is_table_chrome(&cols) {
            continue;
        }
        if !cols[0].starts_with('i') {
            continue;
        }
        let repo = cols[1];
        let name = cols[2];
        let version = cols[3];
        let arch = cols.get(4).copied().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if !repo.is_empty() {
            metadata.insert("repository".to_owned(), repo.to_owned());
        }
        if !arch.is_empty() {
            metadata.insert("arch".to_owned(), arch.to_owned());
        }
        pkgs.push(Package {
            name: name.to_owned(),
            version: version.to_owned(),
            metadata,
        });
    }
    pkgs
}

fn parse_zypper_search(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        if !line.contains('|') {
            continue;
        }
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        if cols.len() < 3 || is_table_chrome(&cols) {
            continue;
        }
        let name = cols[1];
        if name.is_empty() {
            continue;
        }
        let mut metadata = BTreeMap::new();
        let (version, desc) = if cols.len() >= 6 {
            // `zypper search -s`: S | Name | Type | Version | Arch | Repository
            if !cols[2].is_empty() {
                metadata.insert("type".to_owned(), cols[2].to_owned());
            }
            if !cols[4].is_empty() {
                metadata.insert("arch".to_owned(), cols[4].to_owned());
            }
            if !cols[5].is_empty() {
                metadata.insert("repository".to_owned(), cols[5].to_owned());
            }
            (cols[3], "")
        } else {
            // `zypper search`: S | Name | Summary | Type
            let summary = cols[2];
            if !summary.is_empty() {
                metadata.insert("description".to_owned(), summary.to_owned());
            }
            if let Some(kind) = cols.get(3).copied()
                && !kind.is_empty()
            {
                metadata.insert("type".to_owned(), kind.to_owned());
            }
            ("", summary)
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
        pkgs.push(Package {
            name: name.to_owned(),
            version: version.to_owned(),
            metadata,
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), ZypperError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(ZypperError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, ZypperError> {
    if !output.status.success() {
        return Err(ZypperError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| ZypperError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 zypper stdout".to_vec(),
    })
}
