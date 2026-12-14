//! Explicit process-based macOS MacPorts (`port`) package management backend.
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

/// Failure while invoking MacPorts.
#[non_exhaustive]
#[derive(Debug)]
pub enum MacPortsError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// MacPorts returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for MacPortsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "macports process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe port query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported macports option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "port exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for MacPortsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::UnsupportedOption(_) | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit macOS MacPorts (`port`) CLI backend.
#[derive(Clone, Debug)]
pub struct MacPorts {
    executable: PathBuf,
}

impl Default for MacPorts {
    fn default() -> Self {
        Self::new()
    }
}

impl MacPorts {
    /// Uses `port` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("port")
    }

    /// Uses an explicit `port` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `port` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Updates MacPorts base and synchronizes the Ports tree (`port selfupdate`).
    ///
    /// This is an explicit opt-in operation because it may compile or replace
    /// the MacPorts base installation; [`UpdateSources`] runs `port sync` only.
    pub fn selfupdate(&self) -> Result<(), MacPortsError> {
        let output = bound_status(
            self.command()
                .arg("selfupdate")
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| MacPortsError::Io(exec_err_to_io(err)))?;
        check(output)
    }

    fn run_pkg(
        &self,
        verb: &str,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), MacPortsError> {
        reject_action_extra(options)?;
        if options.version.is_some() {
            return Err(MacPortsError::UnsupportedOption("version".to_owned()));
        }
        if is_pseudo_port(package.as_str()) {
            return Err(MacPortsError::InvalidQuery);
        }
        validate_flags(&options.flags)?;
        let output = bound_status(
            self.command()
                .arg(verb)
                .args(&options.flags)
                .args(["--", package.as_str()])
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| MacPortsError::Io(exec_err_to_io(err)))?;
        check(output)
    }

    fn text_output(&self, args: &[&str], flags: &[String]) -> Result<String, MacPortsError> {
        validate_flags(flags)?;
        let output = bound_capture(
            self.command()
                .args(args)
                .args(flags)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| MacPortsError::Io(exec_err_to_io(err)))?;
        check_capture(output)
    }
}

impl Install for MacPorts {
    type Error = MacPortsError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_pkg("install", package, options)
    }
}

impl Remove for MacPorts {
    type Error = MacPortsError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_pkg("uninstall", package, options)
    }
}

impl Update for MacPorts {
    type Error = MacPortsError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_pkg("upgrade", package, options)
    }
}

impl UpdateSources for MacPorts {
    type Error = MacPortsError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        if options.version.is_some() {
            return Err(MacPortsError::UnsupportedOption("version".to_owned()));
        }
        validate_flags(&options.flags)?;
        let output = bound_status(
            self.command()
                .arg("sync")
                .args(&options.flags)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| MacPortsError::Io(exec_err_to_io(err)))?;
        check(output)
    }
}

impl List for MacPorts {
    type Error = MacPortsError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        validate_version_opt(options.version.as_deref())?;
        let stdout = self.text_output(&["installed"], &options.flags)?;
        Ok(parse_installed(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for MacPorts {
    type Error = MacPortsError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        if is_pseudo_port(package.as_str()) {
            return Err(MacPortsError::InvalidQuery);
        }
        let stdout = self.text_output(&["installed", "--", package.as_str()], &[])?;
        Ok(parse_installed(&stdout, package.as_str(), None)
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}

impl Search for MacPorts {
    type Error = MacPortsError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = bound_capture(
            self.command()
                .args(["search", "--line"])
                .args(&options.flags)
                .args(["--", query])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| MacPortsError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        Ok(parse_search_line(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

fn is_pseudo_port(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "all"
            | "installed"
            | "outdated"
            | "uninstalled"
            | "active"
            | "inactive"
            | "leaves"
            | "requested"
            | "unrequested"
            | "obsolete"
            | "current"
    )
}

fn validate_flags(flags: &[String]) -> Result<(), MacPortsError> {
    if !validate_cli_flags(flags) {
        return Err(MacPortsError::InvalidQuery);
    }
    Ok(())
}

fn validate_version_opt(version: Option<&str>) -> Result<(), MacPortsError> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(MacPortsError::InvalidQuery);
    }
    Ok(())
}

fn reject_extra(options: &QueryOptions) -> Result<(), MacPortsError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(MacPortsError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), MacPortsError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(MacPortsError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), MacPortsError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(MacPortsError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(MacPortsError::InvalidQuery);
    }
    Ok(())
}

fn parse_installed(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("The following ports")
            || trimmed.starts_with("None of the specified ports")
        {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(name) = cols.next() else {
            continue;
        };
        let raw_ver = cols.next().unwrap_or("");
        let version = raw_ver.strip_prefix('@').unwrap_or(raw_ver).to_owned();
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

fn parse_search_line(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split('\t');
        let (name, version, categories, desc) = if let Some(n) = cols.next()
            && let Some(v) = cols.next()
        {
            let third = cols.next().map(|s| s.trim().to_owned());
            let fourth = cols.next().map(|s| s.trim().to_owned());
            if fourth.is_some() {
                (n.trim().to_owned(), v.trim().to_owned(), third, fourth)
            } else {
                (n.trim().to_owned(), v.trim().to_owned(), None, third)
            }
        } else {
            let mut ws = trimmed.split_whitespace();
            let Some(n) = ws.next() else { continue };
            let v = ws.next().unwrap_or("").to_owned();
            (n.to_owned(), v, None, None)
        };
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if let Some(c) = categories
            && !c.is_empty()
        {
            metadata.insert("categories".to_owned(), c);
        }
        if let Some(d) = desc
            && !d.is_empty()
        {
            metadata.insert("description".to_owned(), d);
        }
        pkgs.push(Package {
            name,
            version,
            metadata,
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), MacPortsError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(MacPortsError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, MacPortsError> {
    if !output.status.success() {
        return Err(MacPortsError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| MacPortsError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 port stdout".to_vec(),
    })
}
