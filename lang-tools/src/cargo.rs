//! Explicit process-based Cargo executable installation.
//!
//! This backend installs, removes, lists and searches crates that provide
//! executables. It passes arguments directly to Cargo, starts no shell, and
//! never requests elevation. Installing builds from source and can replace
//! existing executables; the crate README lists the rules Cargo applies.
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
};

use crate::{bound_capture, bound_status, sanitize_stderr, validate_cli_flags_str};

/// Failure while invoking Cargo.
#[derive(Debug)]
#[non_exhaustive]
pub enum CargoError {
    /// The process could not be started or its output could not be read.
    Io(std::io::Error),
    /// The supplied package query is empty when required, or contains a NUL
    /// byte.
    InvalidQuery,
    /// A provider-specific query option is not supported by this operation.
    UnsupportedOption(String),
    /// A provider-specific query option has the wrong type or range.
    InvalidOption {
        /// Option key from [`QueryOptions::extra`].
        key: String,
        /// The accepted type and range, for the error message.
        expected: &'static str,
    },
    /// Cargo's output was not valid UTF-8 or did not match the expected format.
    InvalidOutput,
    /// Cargo returned an unsuccessful exit status.
    CommandFailed {
        /// The process exit status.
        status: ExitStatus,
        /// Captured standard error.
        stderr: Vec<u8>,
    },
}

impl std::fmt::Display for CargoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cargo process: {error}"),
            Self::InvalidQuery => f.write_str("invalid cargo query: empty or contains a NUL byte"),
            Self::UnsupportedOption(key) => write!(f, "unsupported cargo query option: {key}"),
            Self::InvalidOption { key, expected } => {
                write!(f, "invalid cargo query option `{key}`: expected {expected}")
            }
            Self::InvalidOutput => f.write_str("invalid cargo output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "cargo exited with {status}: {}",
                String::from_utf8_lossy(stderr)
            ),
        }
    }
}

impl Error for CargoError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidQuery
            | Self::UnsupportedOption(_)
            | Self::InvalidOption { .. }
            | Self::InvalidOutput
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// A Cargo installation backed by the `cargo` executable.
///
/// The default constructor resolves `cargo` from `PATH`. The install root is
/// Cargo's own default unless [`with_install_root`](Cargo::with_install_root) is
/// used. Cargo's normal environment and configuration still apply.
#[derive(Debug, Clone)]
pub struct Cargo {
    executable: PathBuf,
    install_root: Option<PathBuf>,
}

impl Default for Cargo {
    fn default() -> Self {
        Self::new()
    }
}

impl Cargo {
    /// Uses `cargo` from the current process's `PATH`.
    pub fn new() -> Self {
        Self::with_executable("cargo")
    }

    /// Uses an explicit executable, useful for a configured installation or a
    /// test fixture.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            install_root: None,
        }
    }

    /// Uses an explicit install root for install, remove and list.
    ///
    /// The path is passed to Cargo as given, so a relative path is resolved
    /// against the caller's working directory. This affects installed
    /// executables and Cargo's install tracking under the root, not Cargo's
    /// registry or build cache.
    pub fn with_install_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.install_root = Some(root.into());
        self
    }

    /// The configured executable; a relative path is resolved when spawned.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// The configured install root, or `None` for Cargo's default.
    pub fn install_root(&self) -> Option<&Path> {
        self.install_root.as_deref()
    }

    /// Creates a native `cargo` command for operations this backend does not
    /// wrap.
    ///
    /// The command inherits the calling process's environment and working
    /// directory until the caller changes them. Arguments, environment, stdio,
    /// the install root, privilege and exit-status handling are entirely the
    /// caller's responsibility. This method does not execute the command.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    fn with_root(&self, command: Command) -> Result<Command, CargoError> {
        if let Some(root) = &self.install_root {
            if root.as_os_str().is_empty() {
                return Err(CargoError::InvalidOption {
                    key: "install_root".into(),
                    expected: "a non-empty path",
                });
            }
            Ok(command.arg("--root").arg(root))
        } else {
            Ok(command)
        }
    }

    fn run(
        &self,
        action: &str,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), CargoError> {
        if let Some(key) = options.extra.keys().next() {
            return Err(CargoError::UnsupportedOption(key.clone()));
        }
        validate_cli_flags_str(&options.flags).map_err(|expected| CargoError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let mut command = self.with_root(self.command().arg(action))?;
        if let Some(version) = &options.version {
            if action != "install" {
                return Err(CargoError::UnsupportedOption("version".into()));
            }
            if !valid_version_arg(version) {
                return Err(CargoError::InvalidOption {
                    key: "version".into(),
                    expected: "a non-empty version without leading `-` or control characters",
                });
            }
            command = command.args(["--version", version]);
        }
        command = command.args(&options.flags).arg("--").arg(package.as_str());
        self.execute(command)
    }

    fn execute(&self, command: Command) -> Result<(), CargoError> {
        let output = bound_status(command).map_err(CargoError::Io)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(CargoError::CommandFailed {
                status: output.status,
                stderr: sanitize_stderr(&output.stderr),
            })
        }
    }

    fn list_command(&self) -> Result<Command, CargoError> {
        Ok(self
            .with_root(self.command().args(["install", "--list"]))?
            // Parsing below expects one record per crate, without colour escapes.
            .env("CARGO_TERM_COLOR", "never"))
    }
}

impl Install for Cargo {
    type Error = CargoError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run("install", package, options)
    }
}

impl Remove for Cargo {
    type Error = CargoError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run("uninstall", package, options)
    }
}

impl List for Cargo {
    type Error = CargoError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        if query.contains('\0') {
            return Err(CargoError::InvalidQuery);
        }
        validate_cli_flags_str(&options.flags).map_err(|expected| CargoError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let output = text_output(self.list_command()?.args(&options.flags))?;
        let mut packages = parse_installed(&output)?;
        packages.retain(|package| {
            package.name.contains(query)
                && options
                    .version
                    .as_ref()
                    .is_none_or(|wanted| &package.version == wanted)
        });
        Ok(packages)
    }
}

impl IsInstalled for Cargo {
    type Error = CargoError;

    /// Checks Cargo's install tracking for an exact crate name.
    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|installed| installed.name == package.as_str()))
    }
}

impl Search for Cargo {
    type Error = CargoError;

    /// Searches the configured registry for crate names and descriptions.
    ///
    /// `query` is required and is passed to Cargo as one argument. The optional
    /// `limit` key in `options.extra` must be a `u32` from 1 to 100 and becomes
    /// Cargo's `--limit`. `options.version` filters the single current version
    /// Cargo reports for each crate; it does not enumerate published versions.
    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        let limit = search_limit(options)?;
        if query.is_empty() || query.contains('\0') {
            return Err(CargoError::InvalidQuery);
        }
        validate_cli_flags_str(&options.flags).map_err(|expected| CargoError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let mut command = self.command().arg("search");
        if let Some(limit) = limit {
            command = command.arg("--limit").arg(limit.to_string());
        }
        command = command
            .args(&options.flags)
            .arg("--")
            .arg(query)
            .env("CARGO_TERM_COLOR", "never");
        let output = text_output(command)?;
        let mut packages = parse_search(&output)?;
        if let Some(wanted) = &options.version {
            packages.retain(|package| &package.version == wanted);
        }
        Ok(packages)
    }
}

fn valid_version_arg(version: &str) -> bool {
    !version.is_empty()
        && !version.starts_with('-')
        && !version
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\0')
        && crate::windows_argument_is_safe(version)
}

fn text_output(command: Command) -> Result<String, CargoError> {
    let output: Output = bound_capture(command).map_err(CargoError::Io)?;
    if !output.status.success() {
        return Err(CargoError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| CargoError::InvalidOutput)
}

const LIMIT_EXPECTED: &str = "a u32 from 1 to 100";

fn reject_extra(options: &QueryOptions) -> Result<(), CargoError> {
    match options.extra.keys().next() {
        Some(key) => Err(CargoError::UnsupportedOption(key.clone())),
        None => Ok(()),
    }
}

fn search_limit(options: &QueryOptions) -> Result<Option<u32>, CargoError> {
    let mut limit = None;
    for (key, value) in &options.extra {
        if key != "limit" {
            return Err(CargoError::UnsupportedOption(key.clone()));
        }
        let value = value
            .downcast_ref::<u32>()
            .ok_or_else(|| CargoError::InvalidOption {
                key: key.clone(),
                expected: LIMIT_EXPECTED,
            })?;
        if !(1..=100).contains(value) {
            return Err(CargoError::InvalidOption {
                key: key.clone(),
                expected: LIMIT_EXPECTED,
            });
        }
        limit = Some(*value);
    }
    Ok(limit)
}

/// Parses `cargo install --list` output.
///
/// Records are unindented `name vVERSION:` lines. Indented binary names are
/// ignored, and a path or git source after the version is ignored.
fn parse_installed(output: &str) -> Result<Vec<Package>, CargoError> {
    let mut packages = Vec::new();
    for line in output.lines() {
        if line.is_empty() || line.starts_with([' ', '\t']) {
            continue;
        }
        let record = line.strip_suffix(':').ok_or(CargoError::InvalidOutput)?;
        let (name, rest) = record.split_once(' ').ok_or(CargoError::InvalidOutput)?;
        let version = rest
            .strip_prefix('v')
            .and_then(|rest| rest.split_whitespace().next())
            .filter(|version| !version.is_empty())
            .ok_or(CargoError::InvalidOutput)?;
        if name.is_empty() {
            return Err(CargoError::InvalidOutput);
        }
        PackageName::new(name).map_err(|_| CargoError::InvalidOutput)?;
        packages.push(Package {
            name: name.into(),
            version: version.into(),
            metadata: Default::default(),
        });
    }
    Ok(packages)
}

/// Parses `cargo search` output.
///
/// Each result is `name = "version"` followed by an optional description. The
/// closing count and the `note:` footer are skipped.
fn parse_search(output: &str) -> Result<Vec<Package>, CargoError> {
    let mut packages = Vec::new();
    for line in output.lines() {
        if line.is_empty() || line.starts_with("...") || line.starts_with("note:") {
            continue;
        }
        let (name, rest) = line.split_once(" = \"").ok_or(CargoError::InvalidOutput)?;
        let (version, _) = rest.split_once('"').ok_or(CargoError::InvalidOutput)?;
        if name.is_empty() || version.is_empty() {
            return Err(CargoError::InvalidOutput);
        }
        PackageName::new(name).map_err(|_| CargoError::InvalidOutput)?;
        packages.push(Package {
            name: name.into(),
            version: version.into(),
            metadata: Default::default(),
        });
    }
    Ok(packages)
}
