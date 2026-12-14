//! Explicit process-based RubyGems (`gem`) executable installation backend.
//!
//! RubyGems treats `--` as the separator for native-extension build arguments,
//! not as an option terminator, so package operands are passed directly after
//! strict validation rather than after `--`.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update,
};

use crate::{
    bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str, windows_argument_is_safe,
};

/// Failure while invoking RubyGems (`gem`).
#[non_exhaustive]
#[derive(Debug)]
pub enum GemError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Invalid RubyGems version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// `gem` output was not valid UTF-8.
    InvalidOutput,
    /// `gem` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for GemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "gem process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe gem query"),
            Self::InvalidVersion => f.write_str("invalid gem version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported gem query option: {key}"),
            Self::InvalidOutput => f.write_str("invalid gem output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "gem exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for GemError {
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

/// Explicit `gem` CLI backend.
#[derive(Clone, Debug)]
pub struct Gem {
    executable: PathBuf,
    user_install: bool,
}

impl Default for Gem {
    fn default() -> Self {
        Self::new()
    }
}

impl Gem {
    /// Uses `gem` from `PATH`.
    pub fn new() -> Self {
        Self::with_executable("gem")
    }

    /// Uses an explicit `gem` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            user_install: false,
        }
    }

    /// Controls whether `--user-install` is passed to `install` and `update`.
    pub fn with_user_install(mut self, user_install: bool) -> Self {
        self.user_install = user_install;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Creates a native `gem` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs `package` pinned to an exact `version` (`gem install [--user-install] --no-document -v <v> <pkg>`).
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), GemError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn text_output(&self, args: &[&str], flags: &[String]) -> Result<String, GemError> {
        validate_cli_flags_str(flags).map_err(|msg| {
            GemError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(self.command().args(args).args(flags).env("LC_ALL", "C"))
            .map_err(GemError::Io)?;
        check_capture(output)
    }
}

impl Install for Gem {
    type Error = GemError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(GemError::UnsupportedOption(key.clone()));
        }
        validate_query(package.as_str(), false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            GemError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("install");
        if self.user_install {
            cmd = cmd.arg("--user-install");
        }
        cmd = cmd.arg("--no-document");
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.args(["-v", version]);
        }
        cmd = cmd.args(&options.flags).arg(package.as_str());
        check(bound_status(cmd).map_err(GemError::Io)?)
    }
}

impl Remove for Gem {
    type Error = GemError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(GemError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(GemError::UnsupportedOption("version".into()));
        }
        validate_query(package.as_str(), false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            GemError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_status(
            self.command()
                .args(["uninstall", "--all", "--executables"])
                .args(&options.flags)
                .arg(package.as_str()),
        )
        .map_err(GemError::Io)?;
        check(output)
    }
}

impl Update for Gem {
    type Error = GemError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(GemError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(GemError::UnsupportedOption("version".into()));
        }
        validate_query(package.as_str(), false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            GemError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let mut cmd = self.command().arg("update");
        if self.user_install {
            cmd = cmd.arg("--user-install");
        }
        cmd = cmd
            .arg("--no-document")
            .args(&options.flags)
            .arg(package.as_str());
        check(bound_status(cmd).map_err(GemError::Io)?)
    }
}

impl List for Gem {
    type Error = GemError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(GemError::UnsupportedOption(key.clone()));
        }
        validate_query(query, true)?;
        let stdout = self.text_output(&["list", "--local"], &options.flags)?;
        Ok(parse_gem_list(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for Gem {
    type Error = GemError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}

impl Search for Gem {
    type Error = GemError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(GemError::UnsupportedOption(key.clone()));
        }
        validate_query(query, false)?;
        validate_cli_flags_str(&options.flags).map_err(|msg| {
            GemError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))
        })?;
        let output = bound_capture(
            self.command()
                .args(["search", "--remote"])
                .args(&options.flags)
                .arg(query)
                .env("LC_ALL", "C"),
        )
        .map_err(GemError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_gem_list(&stdout, "", options.version.as_deref()))
    }
}

fn validate_version(version: &str) -> Result<(), GemError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(GemError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), GemError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(GemError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(GemError::InvalidQuery);
    }
    Ok(())
}

fn parse_gem_list(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("***") {
            continue;
        }
        let Some((name_part, rest)) = trimmed.split_once(" (") else {
            continue;
        };
        let name = name_part.trim();
        let inner = rest.strip_suffix(')').unwrap_or(rest).trim();
        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        let mut versions = inner
            .split(',')
            .map(|part| {
                let token = part.trim();
                token.strip_prefix("default:").unwrap_or(token).trim()
            })
            .filter(|v| !v.is_empty());
        let first_ver = versions.clone().next().unwrap_or("");
        let version = match wanted_ver {
            Some(wanted) => {
                if !versions.any(|v| v == wanted) {
                    continue;
                }
                wanted.to_owned()
            }
            None => first_ver.to_owned(),
        };
        pkgs.push(Package {
            name: name.to_owned(),
            version,
            metadata: BTreeMap::new(),
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), GemError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(GemError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, GemError> {
    if !output.status.success() {
        return Err(GemError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| GemError::InvalidOutput)
}
