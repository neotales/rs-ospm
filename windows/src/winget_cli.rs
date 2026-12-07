//! Explicit process-based Windows Package Manager (`winget`) backend.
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

use crate::exec_err_to_io;

/// WinGet installation scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WingetScope {
    /// Current user (`--scope user`).
    User,
    /// Machine-wide (`--scope machine`).
    Machine,
}

impl WingetScope {
    const fn as_arg(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Machine => "machine",
        }
    }
}

/// Failure while invoking WinGet.
#[derive(Debug)]
pub enum WingetError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or metacharacter-containing query.
    InvalidQuery,
    /// Empty or unsafe explicit version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// WinGet returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for WingetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "winget process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe winget query"),
            Self::InvalidVersion => f.write_str("invalid winget package version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported winget query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "winget exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for WingetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery
            | Self::InvalidVersion
            | Self::UnsupportedOption(_)
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit `winget` CLI backend.
#[derive(Clone, Debug)]
pub struct Winget {
    executable: PathBuf,
    scope: Option<WingetScope>,
    accept_agreements: bool,
    disable_interactivity: bool,
}

impl Default for Winget {
    fn default() -> Self {
        Self::new()
    }
}

impl Winget {
    /// Uses `winget` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("winget")
    }

    /// Uses an explicit `winget` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            scope: None,
            accept_agreements: false,
            disable_interactivity: false,
        }
    }

    /// Sets the optional `--scope` (`user` or `machine`).
    pub fn with_scope(mut self, scope: Option<WingetScope>) -> Self {
        self.scope = scope;
        self
    }

    /// Controls `--accept-package-agreements` and `--accept-source-agreements`.
    pub fn with_accept_agreements(mut self, accept: bool) -> Self {
        self.accept_agreements = accept;
        self
    }

    /// Controls `--disable-interactivity`.
    pub fn with_disable_interactivity(mut self, disable: bool) -> Self {
        self.disable_interactivity = disable;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `winget` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs an exact package ID pinned to `version`.
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), WingetError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn text_output(&self, args: &[&str], flags: &[String]) -> Result<String, WingetError> {
        let output = self
            .command()
            .args(args)
            .args(flags)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| WingetError::Io(exec_err_to_io(err)))?;
        check_capture(output)
    }
}

impl Install for Winget {
    type Error = WingetError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        let mut cmd = self
            .command()
            .args(["install", "--exact", "--id", package.as_str()]);
        if self.accept_agreements {
            cmd = cmd.args(["--accept-package-agreements", "--accept-source-agreements"]);
        }
        if self.disable_interactivity {
            cmd = cmd.arg("--disable-interactivity");
        }
        if let Some(scope) = self.scope {
            cmd = cmd.args(["--scope", scope.as_arg()]);
        }
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.args(["--version", version]);
        }
        cmd = cmd
            .args(&options.flags)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped());
        check(
            cmd.exec()
                .map_err(|err| WingetError::Io(exec_err_to_io(err)))?,
        )
    }
}

impl Remove for Winget {
    type Error = WingetError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        let mut cmd = self
            .command()
            .args(["uninstall", "--exact", "--id", package.as_str()]);
        if self.disable_interactivity {
            cmd = cmd.arg("--disable-interactivity");
        }
        cmd = cmd
            .args(&options.flags)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped());
        check(
            cmd.exec()
                .map_err(|err| WingetError::Io(exec_err_to_io(err)))?,
        )
    }
}

impl Update for Winget {
    type Error = WingetError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        let mut cmd = self
            .command()
            .args(["upgrade", "--exact", "--id", package.as_str()]);
        if self.accept_agreements {
            cmd = cmd.args(["--accept-package-agreements", "--accept-source-agreements"]);
        }
        if self.disable_interactivity {
            cmd = cmd.arg("--disable-interactivity");
        }
        cmd = cmd
            .args(&options.flags)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped());
        check(
            cmd.exec()
                .map_err(|err| WingetError::Io(exec_err_to_io(err)))?,
        )
    }
}

impl UpdateSources for Winget {
    type Error = WingetError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        let output = self
            .command()
            .args(["source", "update"])
            .args(&options.flags)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped())
            .exec()
            .map_err(|err| WingetError::Io(exec_err_to_io(err)))?;
        check(output)
    }
}

impl List for Winget {
    type Error = WingetError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        let mut args = vec!["list"];
        if self.accept_agreements {
            args.push("--accept-source-agreements");
        }
        if !query.is_empty() {
            args.push("--query");
            args.push(query);
        }
        let stdout = self.text_output(&args, &options.flags)?;
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for Winget {
    type Error = WingetError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let mut args = vec!["list", "--exact", "--id", package.as_str()];
        if self.accept_agreements {
            args.push("--accept-source-agreements");
        }
        let stdout = self.text_output(&args, &[])?;
        Ok(stdout.lines().any(|line| line.contains(package.as_str())))
    }
}

impl Search for Winget {
    type Error = WingetError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        let mut args = vec!["search", query];
        if self.accept_agreements {
            args.push("--accept-source-agreements");
        }
        let stdout = self.text_output(&args, &options.flags)?;
        Ok(parse_whitespace_table(
            &stdout,
            query,
            options.version.as_deref(),
        ))
    }
}

fn reject_extra(options: &QueryOptions) -> Result<(), WingetError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(WingetError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), WingetError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(WingetError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_version(version: &str) -> Result<(), WingetError> {
    if version.trim().is_empty()
        || version.starts_with('-')
        || version.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(WingetError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), WingetError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(WingetError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(WingetError::InvalidQuery);
    }
    Ok(())
}

fn parse_whitespace_table(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Name ")
            || trimmed
                .chars()
                .all(|c| c == '-' || c == '=' || c.is_whitespace())
        {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(name) = cols.next() else {
            continue;
        };
        let version = cols.next().unwrap_or("").to_owned();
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

fn check(output: Output) -> Result<(), WingetError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(WingetError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        })
    }
}

fn check_capture(output: Output) -> Result<String, WingetError> {
    if !output.status.success() {
        return Err(WingetError::CommandFailed {
            status: output.status,
            stderr: output.stderr,
        });
    }
    String::from_utf8(output.stdout).map_err(|_| WingetError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 winget stdout".to_vec(),
    })
}
