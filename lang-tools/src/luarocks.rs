//! Explicit process-based LuaRocks (`luarocks`) package and CLI tool backend.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
};

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking `luarocks`.
#[non_exhaustive]
#[derive(Debug)]
pub enum LuaRocksError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Invalid rock version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `luarocks` output was not valid UTF-8.
    InvalidOutput,
    /// `luarocks` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for LuaRocksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "luarocks process: {err}"),
            Self::InvalidQuery => {
                f.write_str("invalid, empty, flag-like, or unsafe luarocks query")
            }
            Self::InvalidVersion => f.write_str("invalid luarocks version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported luarocks query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid luarocks output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "luarocks exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for LuaRocksError {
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

/// Explicit `luarocks` CLI backend.
#[derive(Clone, Debug)]
pub struct LuaRocks {
    executable: PathBuf,
    local: bool,
}

impl Default for LuaRocks {
    fn default() -> Self {
        Self::new()
    }
}

impl LuaRocks {
    /// Uses `luarocks` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("luarocks")
    }

    /// Uses an explicit `luarocks` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            local: false,
        }
    }

    /// Controls whether `--local` is passed to `install`, `remove`, and `list`.
    pub fn with_local(mut self, local: bool) -> Self {
        self.local = local;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `luarocks` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs `package` pinned to `version` (`luarocks install [--local] <pkg> <ver>`).
    pub fn install_version(
        &self,
        package: &PackageName,
        version: &str,
    ) -> Result<(), LuaRocksError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }
}

impl Install for LuaRocks {
    type Error = LuaRocksError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(LuaRocksError::UnsupportedOption(key.clone()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            LuaRocksError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("install");
        if self.local {
            cmd = cmd.arg("--local");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(package.as_str());
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.arg(version);
        }
        check(bound_status(cmd).map_err(LuaRocksError::Io)?)
    }
}

impl Remove for LuaRocks {
    type Error = LuaRocksError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(LuaRocksError::UnsupportedOption(key.clone()));
        }
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            LuaRocksError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("remove");
        if self.local {
            cmd = cmd.arg("--local");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(package.as_str());
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.arg(version);
        }
        check(bound_status(cmd).map_err(LuaRocksError::Io)?)
    }
}

impl List for LuaRocks {
    type Error = LuaRocksError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(LuaRocksError::UnsupportedOption(key.clone()));
        }
        validate_query(query, true)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            LuaRocksError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("list");
        if self.local {
            cmd = cmd.arg("--local");
        }
        let output = bound_capture(
            cmd.arg("--porcelain")
                .args(&options.flags)
                .env("LC_ALL", "C"),
        )
        .map_err(LuaRocksError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_porcelain(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for LuaRocks {
    type Error = LuaRocksError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(package.as_str())))
    }
}

impl Search for LuaRocks {
    type Error = LuaRocksError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(LuaRocksError::UnsupportedOption(key.clone()));
        }
        validate_query(query, false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            LuaRocksError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["search", "--porcelain"])
                .args(&options.flags)
                .arg("--")
                .arg(query)
                .env("LC_ALL", "C"),
        )
        .map_err(LuaRocksError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_porcelain(&stdout, "", options.version.as_deref()))
    }
}

fn validate_version(version: &str) -> Result<(), LuaRocksError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(LuaRocksError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), LuaRocksError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(LuaRocksError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(LuaRocksError::InvalidQuery);
    }
    Ok(())
}

fn parse_porcelain(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split('\t');
        let Some(name) = cols.next().map(str::trim) else {
            continue;
        };
        let version = cols.next().unwrap_or("").trim().to_owned();
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if let Some(status) = cols.next().map(str::trim)
            && !status.is_empty()
        {
            metadata.insert("status".to_owned(), status.to_owned());
        }
        pkgs.push(Package {
            name: name.to_owned(),
            version,
            metadata,
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), LuaRocksError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(LuaRocksError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, LuaRocksError> {
    if !output.status.success() {
        return Err(LuaRocksError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| LuaRocksError::InvalidOutput)
}
