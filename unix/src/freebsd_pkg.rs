//! Explicit process-based FreeBSD binary package (`pkg`) backend.
//!
//! [`FreebsdPkg`] invokes `pkg` directly through `neotales-exec` without a
//! shell. It covers the standard FreeBSD binary package lifecycle (`pkg query`
//! for installed packages, `pkg search -i -q -S name` per `pkg-search(8)` for
//! remote searches, `pkg install`, `pkg delete`, `pkg upgrade`, and `pkg
//! update`). Privilege escalation is opt-in through [`FreebsdPkg::with_sudo`].
//! Live FreeBSD host verification of the remote search path is deferred to a
//! BSD CI runner because the Linux and Windows test lanes use offline fakes.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update, UpdateSources,
};

use crate::{
    CLI_TIMEOUT, MAX_CLI_OUTPUT_BYTES, exec_err_to_io, sanitize_stderr, validate_cli_flags,
};

/// Failure while invoking FreeBSD `pkg`.
#[non_exhaustive]
#[derive(Debug)]
pub enum FreebsdPkgError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Empty, flag-like, untrimmed, or unsafe query, flag, or option.
    InvalidQuery,
    /// Unsupported option key or field.
    UnsupportedOption(String),
    /// `pkg` output was not valid UTF-8 or could not be parsed deterministically.
    InvalidOutput,
    /// `pkg` returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured and sanitized stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for FreebsdPkgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "pkg process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe pkg query"),
            Self::UnsupportedOption(key) => write!(f, "unsupported pkg option: {key}"),
            Self::InvalidOutput => f.write_str("invalid pkg output"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "pkg exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for FreebsdPkgError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery
            | Self::UnsupportedOption(_)
            | Self::InvalidOutput
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit FreeBSD binary `pkg` backend.
#[derive(Clone, Debug)]
pub struct FreebsdPkg {
    executable: PathBuf,
    assume_yes: bool,
    sudo: bool,
    rootdir: Option<PathBuf>,
    timeout: Duration,
}

impl Default for FreebsdPkg {
    fn default() -> Self {
        Self::new()
    }
}

impl FreebsdPkg {
    /// Uses `pkg` from `PATH` with no confirmation, no `sudo`, and no rootdir override.
    pub fn new() -> Self {
        Self {
            executable: PathBuf::from("pkg"),
            assume_yes: false,
            sudo: false,
            rootdir: None,
            timeout: CLI_TIMEOUT,
        }
    }

    /// Uses an explicit `pkg` executable path.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            ..Self::new()
        }
    }

    /// Controls whether `-y` is passed to `install`, `delete`, and `upgrade`.
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Controls whether mutating and query commands are prefixed with `sudo --`.
    pub fn with_sudo(mut self, sudo: bool) -> Self {
        self.sudo = sudo;
        self
    }

    /// Sets a global `--rootdir <dir>` passed before the `pkg` subcommand.
    pub fn with_rootdir(mut self, rootdir: impl Into<PathBuf>) -> Self {
        self.rootdir = Some(rootdir.into());
        self
    }

    /// Overrides the per-process timeout (default 300 seconds).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Whether `-y` is passed to mutating package operations.
    pub fn assume_yes(&self) -> bool {
        self.assume_yes
    }

    /// Whether commands are invoked through `sudo --`.
    pub fn sudo(&self) -> bool {
        self.sudo
    }

    /// Configured rootdir override, if any.
    pub fn rootdir(&self) -> Option<&Path> {
        self.rootdir.as_deref()
    }

    /// Configured process timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Creates a native `pkg` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        let mut command = if self.sudo {
            let mut sudo = Command::new("sudo");
            sudo = sudo.arg("--").arg(&self.executable);
            sudo
        } else {
            Command::new(&self.executable)
        };
        if let Some(rootdir) = &self.rootdir {
            command = command.arg("--rootdir").arg(rootdir);
        }
        command
    }

    fn base_command(&self) -> Result<Command, FreebsdPkgError> {
        if self.executable.as_os_str().is_empty() {
            return Err(FreebsdPkgError::InvalidQuery);
        }
        if let Some(text) = self.executable.to_str()
            && text.chars().any(|ch| ch == '\0' || ch.is_control())
        {
            return Err(FreebsdPkgError::InvalidQuery);
        }
        if let Some(rootdir) = &self.rootdir {
            if rootdir.as_os_str().is_empty() {
                return Err(FreebsdPkgError::InvalidQuery);
            }
            if let Some(text) = rootdir.to_str()
                && text.chars().any(|ch| ch == '\0' || ch.is_control())
            {
                return Err(FreebsdPkgError::InvalidQuery);
            }
        }
        Ok(self.command())
    }

    fn bounded_status(&self, command: Command) -> Result<Output, FreebsdPkgError> {
        command
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped())
            .max_output_bytes(MAX_CLI_OUTPUT_BYTES)
            .fail_on_output_limit(true)
            .timeout(self.timeout)
            .exec()
            .map_err(|err| FreebsdPkgError::Io(exec_err_to_io(err)))
    }

    fn bounded_capture(&self, command: Command) -> Result<Output, FreebsdPkgError> {
        command
            .stdin(Stdio::null())
            .max_output_bytes(MAX_CLI_OUTPUT_BYTES)
            .fail_on_output_limit(true)
            .timeout(self.timeout)
            .output()
            .map_err(|err| FreebsdPkgError::Io(exec_err_to_io(err)))
    }

    fn run_mutating(
        &self,
        subcommand: &str,
        package: Option<&PackageName>,
        options: &ActionOptions,
    ) -> Result<(), FreebsdPkgError> {
        reject_action_extra(options)?;
        validate_flags(&options.flags)?;
        let mut command = self.base_command()?.arg(subcommand);
        if self.assume_yes {
            command = command.arg("-y");
        }
        command = command.args(&options.flags);
        if let Some(package) = package {
            command = command.arg("--").arg(package.as_str());
        }
        check(self.bounded_status(command)?)
    }
}

impl Install for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Installs one package (`pkg install [-y] [flags] -- <pkg>`).
    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("install", Some(package), options)
    }
}

impl Remove for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Deletes one package (`pkg delete [-y] [flags] -- <pkg>`).
    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("delete", Some(package), options)
    }
}

impl Update for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Upgrades one installed package (`pkg upgrade [-y] [flags] -- <pkg>`).
    ///
    /// FreeBSD `pkg upgrade` accepts a package name for targeted upgrades,
    /// unlike NetBSD `pkgin upgrade`, which always upgrades the full system.
    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run_mutating("upgrade", Some(package), options)
    }
}

impl UpdateSources for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Refreshes repository catalogues (`pkg update [flags]`).
    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error> {
        reject_action_extra(options)?;
        validate_flags(&options.flags)?;
        let command = self.base_command()?.arg("update").args(&options.flags);
        check(self.bounded_status(command)?)
    }
}

impl List for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Lists installed packages using `pkg query '%n\t%v'`.
    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_query_extra(options)?;
        validate_query(query, true)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = self.bounded_capture(
            self.base_command()?
                .arg("query")
                .args(&options.flags)
                .arg("%n\t%v")
                .env("LC_ALL", "C"),
        )?;
        let stdout = check_capture(output)?;
        parse_query_rows(&stdout, query, options.version.as_deref())
    }
}

impl IsInstalled for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Checks `pkg query '%n\t%v'` for an exact installed package name.
    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        Ok(self
            .list("", &QueryOptions::default())?
            .iter()
            .any(|pkg| pkg.name == package.as_str()))
    }
}

impl Search for FreebsdPkg {
    type Error = FreebsdPkgError;

    /// Searches remote package catalogues using upstream `pkg-search(8)`.
    ///
    /// The command is `pkg search [-r <repo>] -i -q -S name -- <pattern>`:
    /// `-i` is case-insensitive matching, `-q` prints one `<name>-<version>`
    /// line per match, and `-S name` restricts matching to package names.
    /// `pkg search` matches `<pattern>` as a regular expression, so results
    /// returned by upstream are preserved verbatim (no extra literal filter).
    /// Options supplied in `QueryOptions::flags` (such as `-r <repo>`)
    /// strictly precede `--` and the pattern. Each output line is split with
    /// `rsplit_once('-')` because FreeBSD `PKGNAME` versions never contain a
    /// hyphen while names such as `py311-pip` may. Upstream exits with status
    /// 1 and empty stdout/stderr when no package matches; that is a clean
    /// empty result. Exit status 0 with empty stdout is also empty. Any other
    /// non-zero status is an operational error. Live verification on a FreeBSD
    /// host is deferred to a BSD runner.
    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_query_extra(options)?;
        validate_query(query, false)?;
        validate_version_opt(options.version.as_deref())?;
        validate_flags(&options.flags)?;
        let output = self.bounded_capture(
            self.base_command()?
                .arg("search")
                .args(&options.flags)
                .args(["-i", "-q", "-S", "name", "--"])
                .arg(query)
                .env("LC_ALL", "C"),
        )?;
        if output.status.success() {
            let stdout =
                String::from_utf8(output.stdout).map_err(|_| FreebsdPkgError::InvalidOutput)?;
            return Ok(parse_search_rows(&stdout, options.version.as_deref()));
        }
        if output.status.code() == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
            return Ok(Vec::new());
        }
        Err(FreebsdPkgError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn validate_flags(flags: &[String]) -> Result<(), FreebsdPkgError> {
    if !validate_cli_flags(flags) {
        return Err(FreebsdPkgError::InvalidQuery);
    }
    Ok(())
}

fn reject_query_extra(options: &QueryOptions) -> Result<(), FreebsdPkgError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(FreebsdPkgError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn reject_action_extra(options: &ActionOptions) -> Result<(), FreebsdPkgError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(FreebsdPkgError::UnsupportedOption(key.clone()));
    }
    if options.version.is_some() {
        return Err(FreebsdPkgError::UnsupportedOption("version".to_owned()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), FreebsdPkgError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(FreebsdPkgError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query.trim().is_empty()
        || query != query.trim()
        || query.starts_with(['-', '/'])
        || query
            .chars()
            .any(|ch| ch == '\0' || ch.is_control() || "&|<>^%!\"`;$()'*?{}".contains(ch))
    {
        return Err(FreebsdPkgError::InvalidQuery);
    }
    Ok(())
}

fn validate_version_opt(version: Option<&str>) -> Result<(), FreebsdPkgError> {
    if let Some(version) = version
        && (version.trim().is_empty()
            || version != version.trim()
            || version.len() > 128
            || version
                .chars()
                .any(|ch| ch == '\0' || ch.is_control() || "&|<>^%!\"`;$()'*?{}".contains(ch)))
    {
        return Err(FreebsdPkgError::InvalidQuery);
    }
    Ok(())
}

fn split_name_version(value: &str) -> Option<(&str, &str)> {
    let (name, version) = value.rsplit_once('-')?;
    if name.is_empty()
        || version.is_empty()
        || !version.bytes().next().is_some_and(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((name, version))
}

fn parse_name_version_row(trimmed: &str) -> Option<(String, String, String)> {
    if let Some((name, rest)) = trimmed.split_once('\t') {
        let (version, description) = match rest.split_once('\t') {
            Some((version, description)) => (version.trim(), description.trim()),
            None => (rest.trim(), ""),
        };
        let name = name.trim();
        if name.is_empty() || version.is_empty() {
            return None;
        }
        return Some((name.to_owned(), version.to_owned(), description.to_owned()));
    }
    let mut cols = trimmed.split_whitespace();
    let first = cols.next()?;
    let remainder: Vec<&str> = cols.collect();
    if let Some((name, version)) = split_name_version(first) {
        return Some((name.to_owned(), version.to_owned(), remainder.join(" ")));
    }
    let (second, tail) = remainder.split_first()?;
    if !second.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((first.to_owned(), (*second).to_owned(), tail.join(" ")))
}

fn parse_rows(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
    match_description: bool,
) -> Result<Vec<Package>, FreebsdPkgError> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut packages = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((name, version, description)) = parse_name_version_row(trimmed) else {
            continue;
        };
        let matches_query = q_lower.is_empty()
            || name.to_ascii_lowercase().contains(&q_lower)
            || (match_description && description.to_ascii_lowercase().contains(&q_lower));
        if !matches_query {
            continue;
        }
        if wanted_ver.is_some_and(|wanted| wanted != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if !description.is_empty() {
            metadata.insert("description".to_owned(), description);
        }
        packages.push(Package {
            name,
            version,
            metadata,
        });
    }
    Ok(packages)
}

fn parse_query_rows(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
) -> Result<Vec<Package>, FreebsdPkgError> {
    parse_rows(stdout, query, wanted_ver, false)
}

fn parse_search_rows(stdout: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let mut packages = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((name, version)) = trimmed.rsplit_once('-') else {
            continue;
        };
        if name.is_empty() || version.is_empty() {
            continue;
        }
        if wanted_ver.is_some_and(|wanted| wanted != version) {
            continue;
        }
        packages.push(Package {
            name: name.to_owned(),
            version: version.to_owned(),
            metadata: BTreeMap::new(),
        });
    }
    packages
}

fn check(output: Output) -> Result<(), FreebsdPkgError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(FreebsdPkgError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, FreebsdPkgError> {
    if output.status.success() {
        String::from_utf8(output.stdout).map_err(|_| FreebsdPkgError::InvalidOutput)
    } else {
        Err(FreebsdPkgError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}
