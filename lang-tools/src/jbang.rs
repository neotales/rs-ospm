//! Explicit process-based JVM CLI application backend via `jbang app`.
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{Package, PackageName};

use crate::{bound_capture, bound_status, sanitize_stderr, validate_cli_flags_os};

/// Validated JBang catalog alias, script reference, or Maven GAV coordinate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JbangAppRef(String);

impl JbangAppRef {
    /// Validates a JBang application target (`hello@jbangdev`, `org.example:tool:1.0`, etc.).
    pub fn new(raw: impl Into<String>) -> Result<Self, InvalidJbangAppRef> {
        let value = raw.into();
        if value.is_empty()
            || value.len() > 256
            || value.starts_with('-')
            || value.starts_with("\\\\")
            || value.starts_with("//")
            || value.contains("..")
            || value
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "&|^%<>\"`;$!".contains(c))
        {
            return Err(InvalidJbangAppRef);
        }
        if let Some(scheme_pos) = value.find("://") {
            let scheme = &value[..scheme_pos];
            if !scheme.eq_ignore_ascii_case("https") {
                return Err(InvalidJbangAppRef);
            }
            let rest = &value[scheme_pos + 3..];
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            if authority.is_empty() || authority.contains('@') {
                return Err(InvalidJbangAppRef);
            }
        }
        Ok(Self(value))
    }

    /// Validated target string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Invalid [`JbangAppRef`] error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidJbangAppRef;

impl fmt::Display for InvalidJbangAppRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid JBang application reference")
    }
}

impl Error for InvalidJbangAppRef {}

/// Failure while invoking `jbang app`.
#[non_exhaustive]
#[derive(Debug)]
pub enum JbangError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// `jbang` output was not valid UTF-8.
    InvalidOutput,
    /// `jbang` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for JbangError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "jbang process: {err}"),
            Self::InvalidOutput => f.write_str("invalid jbang output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "jbang exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for JbangError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidOutput | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit JVM `jbang app` CLI backend.
#[derive(Clone, Debug)]
pub struct Jbang {
    executable: PathBuf,
    force: bool,
}

impl Default for Jbang {
    fn default() -> Self {
        Self::new()
    }
}

impl Jbang {
    /// Uses `jbang` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("jbang")
    }

    /// Uses an explicit `jbang` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            force: false,
        }
    }

    /// Controls whether `--force` is passed to `jbang app install`.
    pub fn with_force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `jbang` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs a JBang app (`jbang app install [--force] [--name <n>] <ref>`).
    pub fn install(
        &self,
        app_ref: &JbangAppRef,
        command_name: Option<&PackageName>,
    ) -> Result<(), JbangError> {
        self.install_with_flags(app_ref, command_name, std::iter::empty::<&OsStr>())
    }

    /// Installs a JBang app with extra CLI flags.
    pub fn install_with_flags<I, S>(
        &self,
        app_ref: &JbangAppRef,
        command_name: Option<&PackageName>,
        flags: I,
    ) -> Result<(), JbangError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags).map_err(|msg| {
            JbangError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().args(["app", "install"]);
        if self.force {
            cmd = cmd.arg("--force");
        }
        if let Some(name) = command_name {
            cmd = cmd.args(["--name", name.as_str()]);
        }
        cmd = cmd.args(&flags).arg("--").arg(app_ref.as_str());
        check(bound_status(cmd).map_err(JbangError::Io)?)
    }

    /// Uninstalls a named JBang app (`jbang app uninstall <name>`).
    pub fn uninstall(&self, name: &PackageName) -> Result<(), JbangError> {
        self.uninstall_with_flags(name, std::iter::empty::<&OsStr>())
    }

    /// Uninstalls a named JBang app with extra CLI flags.
    pub fn uninstall_with_flags<I, S>(&self, name: &PackageName, flags: I) -> Result<(), JbangError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags).map_err(|msg| {
            JbangError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .args(["app", "uninstall"])
                .args(&flags)
                .arg("--")
                .arg(name.as_str()),
        )
        .map_err(JbangError::Io)?;
        check(output)
    }

    /// Lists installed JBang apps (`jbang app list`).
    pub fn list(&self) -> Result<Vec<Package>, JbangError> {
        let output = bound_capture(self.command().args(["app", "list"]).env("LC_ALL", "C"))
            .map_err(JbangError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_app_list(&stdout))
    }

    /// Returns true if a JBang app command is installed.
    pub fn is_installed(&self, name: &PackageName) -> Result<bool, JbangError> {
        Ok(self.list()?.iter().any(|p| p.name == name.as_str()))
    }
}

fn parse_app_list(stdout: &str) -> Vec<Package> {
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("No apps installed")
            || trimmed.starts_with("[jbang]")
        {
            continue;
        }
        if let Some((name, script)) = trimmed.split_once(" = ") {
            let mut metadata = BTreeMap::new();
            let clean_script = script.trim();
            if !clean_script.is_empty() {
                metadata.insert("script".to_owned(), clean_script.to_owned());
            }
            pkgs.push(Package {
                name: name.trim().to_owned(),
                version: String::new(),
                metadata,
            });
        } else if !trimmed.contains(char::is_whitespace) {
            pkgs.push(Package {
                name: trimmed.to_owned(),
                version: String::new(),
                metadata: BTreeMap::new(),
            });
        }
    }
    pkgs
}

fn check(output: Output) -> Result<(), JbangError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(JbangError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, JbangError> {
    if !output.status.success() {
        return Err(JbangError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| JbangError::InvalidOutput)
}
