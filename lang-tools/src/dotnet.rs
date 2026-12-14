//! Explicit process-based .NET CLI tool (`dotnet tool`) backend.
//!
//! Covers `.NET` global, tool-path, and manifest-local executable tools. Project
//! NuGet package references (`dotnet add package`) are intentionally out of scope.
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

/// Scope where `dotnet tool` installs, updates, lists, and uninstalls tools.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum DotnetToolScope {
    /// User-wide global tools (`--global`, default `~/.dotnet/tools`).
    #[default]
    Global,
    /// Dedicated custom directory (`--tool-path <dir>`).
    ToolPath(PathBuf),
    /// Project tool manifest scope (`--local`).
    Local,
}

impl DotnetToolScope {
    fn with_args(&self, cmd: Command) -> Command {
        match self {
            Self::Global => cmd.arg("--global"),
            Self::ToolPath(dir) => cmd.arg("--tool-path").arg(dir),
            Self::Local => cmd.arg("--local"),
        }
    }
}

/// Failure while invoking `dotnet tool`.
#[non_exhaustive]
#[derive(Debug)]
pub enum DotnetError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe search query.
    InvalidQuery,
    /// Invalid NuGet version string.
    InvalidVersion,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// Option value has the wrong type or is out of range.
    InvalidOption {
        /// Option key.
        key: String,
        /// Expected type/range.
        expected: &'static str,
    },
    /// `dotnet` output was not valid UTF-8.
    InvalidOutput,
    /// `dotnet` exited with a non-zero status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for DotnetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "dotnet process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe dotnet query"),
            Self::InvalidVersion => f.write_str("invalid dotnet tool version"),
            Self::UnsupportedOption(key) => write!(f, "unsupported dotnet query option: {key}"),
            Self::InvalidOption { key, expected } => {
                write!(
                    f,
                    "invalid dotnet query option `{key}`: expected {expected}"
                )
            }
            Self::InvalidOutput => f.write_str("invalid dotnet tool output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "dotnet exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for DotnetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery
            | Self::InvalidVersion
            | Self::UnsupportedOption(_)
            | Self::InvalidOption { .. }
            | Self::InvalidOutput
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit `.NET` CLI tool (`dotnet tool`) backend.
#[derive(Clone, Debug)]
pub struct DotnetTool {
    executable: PathBuf,
    scope: DotnetToolScope,
}

impl Default for DotnetTool {
    fn default() -> Self {
        Self::new()
    }
}

impl DotnetTool {
    /// Uses `dotnet` from `PATH` with [`DotnetToolScope::Global`].
    pub fn new() -> Self {
        Self::with_executable("dotnet")
    }

    /// Uses an explicit `dotnet` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            scope: DotnetToolScope::Global,
        }
    }

    /// Configures the installation scope (`Global`, `ToolPath`, or `Local`).
    pub fn with_scope(mut self, scope: DotnetToolScope) -> Self {
        self.scope = scope;
        self
    }

    /// Configured `dotnet` executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Configured scope.
    pub fn scope(&self) -> &DotnetToolScope {
        &self.scope
    }

    /// Creates a native `dotnet` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }

    /// Installs `package` pinned to an exact NuGet `version`.
    pub fn install_version(&self, package: &PackageName, version: &str) -> Result<(), DotnetError> {
        let options = ActionOptions::new().with_version(version);
        self.install_with_options(package, &options)
    }

    fn run_scoped(
        &self,
        subcommand: &str,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), DotnetError> {
        if let Some(key) = options.extra.keys().next() {
            return Err(DotnetError::UnsupportedOption(key.clone()));
        }
        if let DotnetToolScope::ToolPath(dir) = &self.scope
            && dir.as_os_str().is_empty()
        {
            return Err(DotnetError::InvalidOption {
                key: "tool_path".into(),
                expected: "a non-empty path",
            });
        }
        validate_cli_flags_str(&options.flags).map_err(|expected| DotnetError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let mut cmd = self
            .scope
            .with_args(self.command().args(["tool", subcommand]));
        if let Some(version) = &options.version {
            if subcommand != "install" {
                return Err(DotnetError::UnsupportedOption("version".into()));
            }
            validate_version(version)?;
            cmd = cmd.args(["--version", version]);
        }
        cmd = cmd.args(&options.flags).arg("--").arg(package.as_str());
        check(bound_status(cmd).map_err(DotnetError::Io)?)
    }
}

impl Install for DotnetTool {
    type Error = DotnetError;

    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_scoped("install", package, options)
    }
}

impl Remove for DotnetTool {
    type Error = DotnetError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_scoped("uninstall", package, options)
    }
}

impl Update for DotnetTool {
    type Error = DotnetError;

    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_scoped("update", package, options)
    }
}

impl List for DotnetTool {
    type Error = DotnetError;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(DotnetError::UnsupportedOption(key.clone()));
        }
        if let DotnetToolScope::ToolPath(dir) = &self.scope
            && dir.as_os_str().is_empty()
        {
            return Err(DotnetError::InvalidOption {
                key: "tool_path".into(),
                expected: "a non-empty path",
            });
        }
        validate_query(query, true)?;
        validate_cli_flags_str(&options.flags).map_err(|expected| DotnetError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let cmd = self
            .scope
            .with_args(self.command().args(["tool", "list"]))
            .args(&options.flags)
            .env("DOTNET_NOLOGO", "1")
            .env("LC_ALL", "C");
        let output = bound_capture(cmd).map_err(DotnetError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_dotnet_table(
            &stdout,
            query,
            options.version.as_deref(),
            true,
        ))
    }
}

impl IsInstalled for DotnetTool {
    type Error = DotnetError;

    /// NuGet tool package IDs are compared case-insensitively.
    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(package.as_str())))
    }
}

impl Search for DotnetTool {
    type Error = DotnetError;

    /// Searches NuGet tools (`dotnet tool search <query> [--take <1..=100>]`).
    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        let take = search_take(options)?;
        validate_query(query, false)?;
        validate_cli_flags_str(&options.flags).map_err(|expected| DotnetError::InvalidOption {
            key: "flags".into(),
            expected,
        })?;
        let mut cmd = self.command().args(["tool", "search"]);
        if let Some(limit) = take {
            cmd = cmd.args(["--take", &limit.to_string()]);
        }
        let output = bound_capture(
            cmd.args(&options.flags)
                .arg("--")
                .arg(query)
                .env("DOTNET_NOLOGO", "1")
                .env("LC_ALL", "C"),
        )
        .map_err(DotnetError::Io)?;
        let stdout = check_capture(output)?;
        Ok(parse_dotnet_table(
            &stdout,
            "",
            options.version.as_deref(),
            false,
        ))
    }
}

fn validate_version(version: &str) -> Result<(), DotnetError> {
    if version.is_empty()
        || version.len() > 128
        || version.starts_with('-')
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return Err(DotnetError::InvalidVersion);
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), DotnetError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(DotnetError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.starts_with('-')
        || !windows_argument_is_safe(query)
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(DotnetError::InvalidQuery);
    }
    Ok(())
}

fn search_take(options: &QueryOptions) -> Result<Option<u32>, DotnetError> {
    let mut take = None;
    for (key, value) in &options.extra {
        if key != "take" {
            return Err(DotnetError::UnsupportedOption(key.clone()));
        }
        let v = value
            .downcast_ref::<u32>()
            .ok_or_else(|| DotnetError::InvalidOption {
                key: key.clone(),
                expected: "a u32 from 1 to 100",
            })?;
        if !(1..=100).contains(v) {
            return Err(DotnetError::InvalidOption {
                key: key.clone(),
                expected: "a u32 from 1 to 100",
            });
        }
        take = Some(*v);
    }
    Ok(take)
}

fn parse_dotnet_table(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
    has_commands_col: bool,
) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    let mut past_divider = false;
    let mut saw_header = false;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !past_divider {
            if trimmed.chars().all(|c| c == '-') && trimmed.len() >= 3 {
                past_divider = true;
            } else if trimmed.starts_with("Package Id") || trimmed.starts_with("Package ID") {
                saw_header = true;
            }
            continue;
        }
        if !saw_header {
            continue;
        }

        let mut parts = trimmed.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let Some(version) = parts.next() else {
            continue;
        };

        if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
            continue;
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }

        let mut metadata = BTreeMap::new();
        if has_commands_col {
            let rest: Vec<&str> = parts.collect();
            if !rest.is_empty() {
                metadata.insert("commands".to_owned(), rest.join(" "));
            }
        }
        pkgs.push(Package {
            name: name.to_owned(),
            version: version.to_owned(),
            metadata,
        });
    }
    pkgs
}

fn check(output: Output) -> Result<(), DotnetError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(DotnetError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, DotnetError> {
    if !output.status.success() {
        return Err(DotnetError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| DotnetError::InvalidOutput)
}
