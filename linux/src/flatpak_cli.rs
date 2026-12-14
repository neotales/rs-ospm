//! Explicit process-based Flatpak backend with `--user`/`--system` scope
//! control and reverse-DNS application ID validation.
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

/// Flatpak installation target scope.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FlatpakScope {
    /// Per-user installation (`--user`).
    #[default]
    User,
    /// System-wide installation (`--system`).
    System,
}

impl FlatpakScope {
    const fn as_flag(self) -> &'static str {
        match self {
            Self::User => "--user",
            Self::System => "--system",
        }
    }
}

/// Failure while invoking Flatpak.
#[derive(Debug)]
#[non_exhaustive]
pub enum FlatpakError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Invalid reverse-DNS Flatpak application identifier.
    InvalidAppId,
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// Flatpak returned an unsuccessful exit status.
    CommandFailed {
        /// Process exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for FlatpakError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "flatpak process: {err}"),
            Self::InvalidAppId => {
                f.write_str("invalid reverse-DNS flatpak application id (e.g. org.mozilla.firefox)")
            }
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe flatpak query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported flatpak query option: {key}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "flatpak exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for FlatpakError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidAppId
            | Self::InvalidQuery
            | Self::UnsupportedOption(_)
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Validates a reverse-DNS Flatpak application ID (e.g. `org.mozilla.firefox`).
pub fn validate_app_id(id: &str) -> Result<(), FlatpakError> {
    if id.is_empty()
        || id.len() > 255
        || id.starts_with('-')
        || !id.contains('.')
        || id.split('.').any(|seg| {
            seg.is_empty()
                || !seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    {
        return Err(FlatpakError::InvalidAppId);
    }
    Ok(())
}

/// Explicit `flatpak` CLI backend.
#[derive(Clone, Debug)]
pub struct Flatpak {
    executable: PathBuf,
    scope: FlatpakScope,
    noninteractive: bool,
}

impl Default for Flatpak {
    fn default() -> Self {
        Self::new()
    }
}

impl Flatpak {
    /// Uses `flatpak` from `PATH` with [`FlatpakScope::User`].
    pub fn new() -> Self {
        Self::with_executable("flatpak")
    }

    /// Uses an explicit `flatpak` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            scope: FlatpakScope::User,
            noninteractive: false,
        }
    }

    /// Sets the Flatpak scope (`--user` vs `--system`).
    pub fn with_scope(mut self, scope: FlatpakScope) -> Self {
        self.scope = scope;
        self
    }

    /// Controls whether `--noninteractive` is passed to mutating Flatpak commands.
    pub fn with_noninteractive(mut self, noninteractive: bool) -> Self {
        self.noninteractive = noninteractive;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Configured installation scope.
    pub fn scope(&self) -> FlatpakScope {
        self.scope
    }

    /// Creates a native `flatpak` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn run_app_op(
        &self,
        verb: &str,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), FlatpakError> {
        reject_action_extra(options)?;
        if !validate_cli_flags(&options.flags) {
            return Err(FlatpakError::InvalidQuery);
        }
        validate_app_id(package.as_str())?;
        let mut cmd = self.command().arg(verb).arg(self.scope.as_flag());
        if self.noninteractive {
            cmd = cmd.arg("--noninteractive");
        }
        cmd = bound_status(
            cmd.args(&options.flags)
                .arg("--")
                .arg(package.as_str())
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
        check(
            cmd.exec()
                .map_err(|err| FlatpakError::Io(exec_err_to_io(err)))?,
        )
    }

    fn text_output(&self, args: &[&str], flags: &[String]) -> Result<String, FlatpakError> {
        if !validate_cli_flags(flags) {
            return Err(FlatpakError::InvalidQuery);
        }
        let output = bound_capture(
            self.command()
                .args(args)
                .args(flags)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| FlatpakError::Io(exec_err_to_io(err)))?;
        check_capture(output)
    }
}

impl Install for Flatpak {
    type Error = FlatpakError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_app_op("install", package, options)
    }
}

impl Remove for Flatpak {
    type Error = FlatpakError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_app_op("uninstall", package, options)
    }
}

impl Update for Flatpak {
    type Error = FlatpakError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_app_op("update", package, options)
    }
}

impl UpdateSources for Flatpak {
    type Error = FlatpakError;

    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        if !validate_cli_flags(&options.flags) {
            return Err(FlatpakError::InvalidQuery);
        }
        let mut cmd = self
            .command()
            .args(["update", self.scope.as_flag(), "--appstream"]);
        if self.noninteractive {
            cmd = cmd.arg("--noninteractive");
        }
        check(
            bound_status(
                cmd.args(&options.flags)
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::piped()),
            )
            .exec()
            .map_err(|err| FlatpakError::Io(exec_err_to_io(err)))?,
        )
    }
}

impl List for Flatpak {
    type Error = FlatpakError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        let stdout = self.text_output(
            &[
                "list",
                self.scope.as_flag(),
                "--app",
                "--columns=application,version",
            ],
            &options.flags,
        )?;
        Ok(parse_tab_delimited(
            &stdout,
            Some(query),
            options.version.as_deref(),
        ))
    }
}

impl IsInstalled for Flatpak {
    type Error = FlatpakError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        validate_app_id(package.as_str())?;
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| p.name == package.as_str()))
    }
}

impl Search for Flatpak {
    type Error = FlatpakError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        if !validate_cli_flags(&options.flags) {
            return Err(FlatpakError::InvalidQuery);
        }
        let output = bound_capture(
            self.command()
                .args(["search", "--columns=application,version"])
                .args(&options.flags)
                .args(["--", query])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| FlatpakError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        // AppStream search matches summaries/descriptions as well as app IDs, so
        // preserve every upstream result and only apply exact version filtering.
        Ok(parse_tab_delimited(
            &stdout,
            None,
            options.version.as_deref(),
        ))
    }
}

fn reject_extra(options: &QueryOptions) -> Result<(), FlatpakError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(FlatpakError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), FlatpakError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(FlatpakError::UnsupportedOption(key.clone()));
    }
    if options.version.is_some() {
        return Err(FlatpakError::UnsupportedOption("version".to_owned()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), FlatpakError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(FlatpakError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(FlatpakError::InvalidQuery);
    }
    Ok(())
}

fn parse_tab_delimited(
    stdout: &str,
    query: Option<&str>,
    wanted_ver: Option<&str>,
) -> Vec<Package> {
    let q_lower = query.map(|q| q.trim().to_ascii_lowercase());
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split('\t');
        let Some(raw_name) = cols.next() else {
            continue;
        };
        let name = raw_name.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            continue;
        }
        let version = cols.next().unwrap_or("").trim().to_owned();
        if let Some(q_lower) = q_lower.as_deref()
            && !q_lower.is_empty()
            && !name.to_ascii_lowercase().contains(q_lower)
        {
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

fn check(output: Output) -> Result<(), FlatpakError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(FlatpakError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, FlatpakError> {
    if !output.status.success() {
        return Err(FlatpakError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| FlatpakError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 flatpak stdout".to_vec(),
    })
}
