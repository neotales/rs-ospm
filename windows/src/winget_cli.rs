//! Explicit process-based Windows Package Manager (`winget`) backend.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output};
use neotales_ospm_core::{
    ActionOptions, Install, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    Update, UpdateSources, sanitize_stderr,
};

use crate::{
    bound_capture, bound_status, exec_err_to_io, is_windows_cmd_metachar, validate_cli_flags,
    validate_cli_query,
};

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
#[non_exhaustive]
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
        validate_flags(flags)?;
        self.text_output_command(self.command().args(args).args(flags))
    }

    fn text_output_command(&self, cmd: Command) -> Result<String, WingetError> {
        let output = bound_capture(cmd.stdin(Stdio::null()))
            .output()
            .map_err(|err| WingetError::Io(exec_err_to_io(err)))?;
        check_capture_allow_no_match(output)
    }

    fn append_scope_args<'a>(&self, mut args: Vec<&'a str>) -> Vec<&'a str> {
        if let Some(scope) = self.scope {
            args.push("--scope");
            args.push(scope.as_arg());
        }
        args
    }

    fn append_scope_command(&self, cmd: Command) -> Command {
        if let Some(scope) = self.scope {
            cmd.args(["--scope", scope.as_arg()])
        } else {
            cmd
        }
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
        validate_flags(&options.flags)?;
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
        cmd = bound_status(
            cmd.args(&options.flags)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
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
        validate_flags(&options.flags)?;
        let mut cmd = self
            .command()
            .args(["uninstall", "--exact", "--id", package.as_str()]);
        if self.disable_interactivity {
            cmd = cmd.arg("--disable-interactivity");
        }
        cmd = self.append_scope_command(cmd);
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.args(["--version", version]);
        }
        cmd = bound_status(
            cmd.args(&options.flags)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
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
        validate_flags(&options.flags)?;
        let mut cmd = self
            .command()
            .args(["upgrade", "--exact", "--id", package.as_str()]);
        if self.accept_agreements {
            cmd = cmd.args(["--accept-package-agreements", "--accept-source-agreements"]);
        }
        if self.disable_interactivity {
            cmd = cmd.arg("--disable-interactivity");
        }
        cmd = self.append_scope_command(cmd);
        if let Some(version) = &options.version {
            validate_version(version)?;
            cmd = cmd.args(["--version", version]);
        }
        cmd = bound_status(
            cmd.args(&options.flags)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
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
        validate_flags(&options.flags)?;
        if options.version.is_some() {
            return Err(WingetError::UnsupportedOption("version".to_owned()));
        }
        let output = bound_status(
            self.command()
                .args(["source", "update"])
                .args(&options.flags)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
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
        if let Some(ver) = &options.version {
            validate_version(ver)?;
        }
        let mut args = vec!["list"];
        if self.accept_agreements {
            args.push("--accept-source-agreements");
        }
        args = self.append_scope_args(args);
        if !query.is_empty() {
            args.push("--query");
            args.push(query);
        }
        let stdout = self.text_output(&args, &options.flags)?;
        Ok(parse_table(&stdout, query, options.version.as_deref()))
    }
}

impl IsInstalled for Winget {
    type Error = WingetError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let mut args = vec!["list", "--exact", "--id", package.as_str()];
        if self.accept_agreements {
            args.push("--accept-source-agreements");
        }
        args = self.append_scope_args(args);
        let stdout = self.text_output(&args, &[])?;
        let pkgs = parse_table(&stdout, "", None);
        Ok(pkgs.iter().any(|pkg| {
            pkg.name.eq_ignore_ascii_case(package.as_str())
                || pkg
                    .metadata
                    .get("id")
                    .is_some_and(|id| id.eq_ignore_ascii_case(package.as_str()))
        }))
    }
}

impl Search for Winget {
    type Error = WingetError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        validate_flags(&options.flags)?;
        if let Some(ver) = &options.version {
            validate_version(ver)?;
        }
        let mut cmd = self.command().arg("search");
        if self.accept_agreements {
            cmd = cmd.arg("--accept-source-agreements");
        }
        cmd = cmd.args(&options.flags).arg("--").arg(query);
        let stdout = self.text_output_command(cmd)?;
        Ok(parse_table(&stdout, query, options.version.as_deref()))
    }
}

fn validate_flags(flags: &[String]) -> Result<(), WingetError> {
    if !validate_cli_flags(flags, true) {
        return Err(WingetError::InvalidQuery);
    }
    Ok(())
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
        || version != version.trim()
        || version.len() > 128
        || version.starts_with(['-', '/'])
        || version
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || is_windows_cmd_metachar(c))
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
    if !validate_cli_query(query) {
        return Err(WingetError::InvalidQuery);
    }
    Ok(())
}

fn display_width(ch: char) -> usize {
    if ch == '\0' || ch.is_control() {
        return 0;
    }
    let code = ch as u32;
    let zero_width = (0x0300..=0x036F).contains(&code)
        || (0x1AB0..=0x1AFF).contains(&code)
        || (0x1DC0..=0x1DFF).contains(&code)
        || (0x20D0..=0x20FF).contains(&code)
        || (0xFE20..=0xFE2F).contains(&code);
    if zero_width {
        return 0;
    }
    let wide = code == 0x2329
        || code == 0x232A
        || (0x1100..=0x115F).contains(&code)
        || (0x2E80..=0xA4CF).contains(&code)
        || (0xAC00..=0xD7A3).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFE10..=0xFE19).contains(&code)
        || (0xFE30..=0xFE6F).contains(&code)
        || (0xFF00..=0xFF60).contains(&code)
        || (0xFFE0..=0xFFE6).contains(&code)
        || (0x1F300..=0x1FAFF).contains(&code)
        || (0x20000..=0x3FFFD).contains(&code);
    if wide { 2 } else { 1 }
}

fn slice_display(line: &str, start: usize, end: Option<usize>) -> String {
    let mut column = 0usize;
    let mut out = String::new();
    for ch in line.chars() {
        let width = display_width(ch);
        if column >= start && end.is_none_or(|limit| column < limit) {
            out.push(ch);
        }
        column += width;
        if let Some(limit) = end
            && column >= limit
        {
            break;
        }
    }
    out.trim().to_owned()
}

fn char_at_display_column(line: &str, target: usize) -> Option<char> {
    let mut column = 0usize;
    for ch in line.chars() {
        let width = display_width(ch).max(1);
        if target >= column && target < column + width {
            return Some(ch);
        }
        column += width;
        if column > target {
            break;
        }
    }
    None
}

fn is_separator_line(trimmed: &str) -> bool {
    trimmed.contains(['-', '='])
        && trimmed
            .chars()
            .all(|c| c == '-' || c == '=' || c.is_whitespace())
}

fn column_starts_from_separator(separator: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut column = 0usize;
    let mut in_run = false;
    for ch in separator.chars() {
        if ch == '-' || ch == '=' {
            if !in_run {
                starts.push(column);
                in_run = true;
            }
        } else {
            in_run = false;
        }
        column += display_width(ch).max(1);
    }
    starts
}

fn column_starts_from_header(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut column = 0usize;
    let mut previous_whitespace = true;
    for ch in header.chars() {
        let whitespace = ch.is_whitespace();
        if !whitespace && previous_whitespace {
            starts.push(column);
        }
        previous_whitespace = whitespace;
        column += display_width(ch).max(1);
    }
    starts
}

fn table_columns(header: &str, separator: &str) -> Vec<usize> {
    let dash_starts = column_starts_from_separator(separator);
    let columns = if dash_starts.len() >= 2 {
        dash_starts
    } else {
        column_starts_from_header(header)
    };
    if columns.len() >= 2 {
        columns
    } else {
        Vec::new()
    }
}

fn row_is_aligned(line: &str, columns: &[usize], required: usize) -> bool {
    for (index, &start) in columns.iter().take(required).enumerate() {
        if index > 0
            && (start == 0 || !matches!(char_at_display_column(line, start - 1), Some(' ' | '\t')))
        {
            return false;
        }
        if !char_at_display_column(line, start).is_some_and(|ch| !ch.is_whitespace()) {
            return false;
        }
    }
    true
}

fn parse_table(stdout: &str, query: &str, wanted_ver: Option<&str>) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let lines: Vec<String> = stdout
        .split('\n')
        .map(|line| {
            // Strip the CRLF carriage return before splitting on carriage-return
            // progress overwrites. Otherwise a `foo\r\n` row becomes `foo\r`,
            // and `rsplit('\r').next()` discards it as an empty segment.
            let normalized = line.strip_suffix('\r').unwrap_or(line);
            let segment = normalized.rsplit('\r').next().unwrap_or(normalized);
            segment.trim_end().to_owned()
        })
        .collect();
    let mut columns: Vec<usize> = Vec::new();
    let mut pkgs = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_separator_line(trimmed) {
            let header = lines[..index]
                .iter()
                .rev()
                .map(String::as_str)
                .find(|candidate| !candidate.trim().is_empty())
                .unwrap_or("");
            columns = table_columns(header, trimmed);
            continue;
        }
        if columns.is_empty() {
            continue;
        }
        let next_is_separator = lines[index + 1..]
            .iter()
            .map(String::as_str)
            .find(|candidate| !candidate.trim().is_empty())
            .is_some_and(|candidate| is_separator_line(candidate.trim()));
        if next_is_separator {
            columns.clear();
            continue;
        }
        let required = if columns.len() >= 3 { 3 } else { 2 };
        if !row_is_aligned(line, &columns, required) {
            continue;
        }
        let cell = |idx: usize| slice_display(line, columns[idx], columns.get(idx + 1).copied());
        let (primary_name, display, id, version) = if columns.len() >= 3 {
            let display = cell(0);
            let id = cell(1);
            let version = cell(2);
            (id.clone(), Some(display), Some(id), version)
        } else {
            let name = cell(0);
            let version = cell(1);
            (name.clone(), Some(name), None, version)
        };
        if primary_name.is_empty() || version.is_empty() {
            continue;
        }
        if !q_lower.is_empty() {
            let matches_name = primary_name.to_ascii_lowercase().contains(&q_lower)
                || display
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&q_lower));
            if !matches_name {
                continue;
            }
        }
        if wanted_ver.is_some_and(|w| w != version) {
            continue;
        }
        let mut metadata = BTreeMap::new();
        if let Some(id_val) = id {
            metadata.insert("id".to_owned(), id_val);
        }
        if let Some(disp) = display
            && disp != primary_name
        {
            metadata.insert("display_name".to_owned(), disp);
        }
        pkgs.push(Package {
            name: primary_name,
            version,
            metadata,
        });
    }
    pkgs
}

const NO_APPLICATIONS_FOUND_HRESULT: i32 = 0x8A15_0014_u32 as i32;

fn is_no_applications_found(status: &ExitStatus) -> bool {
    let Some(code) = status.code() else {
        return false;
    };
    code == NO_APPLICATIONS_FOUND_HRESULT
        || (cfg!(not(windows)) && code == (NO_APPLICATIONS_FOUND_HRESULT & 0xFF))
}

fn check(output: Output) -> Result<(), WingetError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(WingetError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&String::from_utf8_lossy(&output.stderr)).into_bytes(),
        })
    }
}

fn check_capture_allow_no_match(output: Output) -> Result<String, WingetError> {
    if is_no_applications_found(&output.status) {
        return Ok(String::new());
    }
    if !output.status.success() {
        return Err(WingetError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&String::from_utf8_lossy(&output.stderr)).into_bytes(),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| WingetError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 winget stdout".to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::{NO_APPLICATIONS_FOUND_HRESULT, parse_table};

    #[test]
    fn no_match_hresult_constant_is_signed_handle() {
        assert_eq!(NO_APPLICATIONS_FOUND_HRESULT, -1978335212_i32);
        assert_eq!(NO_APPLICATIONS_FOUND_HRESULT as u32, 2316632084_u32);
    }

    #[test]
    fn table_parser_uses_header_offsets_and_rejects_ambiguous_rows() {
        let output = "\
Name          Id             Version  Available  Source
----------------------------------------------------------------
Foo Tool      Vendor.Foo     1.2.3    1.2.4      winget
No package found for missing
";
        let pkgs = parse_table(output, "", None);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "Vendor.Foo");
        assert_eq!(pkgs[0].version, "1.2.3");
        assert_eq!(pkgs[0].metadata["display_name"], "Foo Tool");
    }

    #[test]
    fn table_parser_handles_single_space_full_columns_and_localized_headers() {
        let output = "\
Nom        Identifiant    Version
------------------------------------
Foo Tool   Vendor.Foo     1.2.3
";
        let pkgs = parse_table(output, "", None);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "Vendor.Foo");
        assert_eq!(pkgs[0].version, "1.2.3");
        assert_eq!(pkgs[0].metadata["display_name"], "Foo Tool");
    }

    #[test]
    fn table_parser_rejects_misaligned_compact_rows() {
        let output = "\
Name Id Version
--------------
Foo Tool Vendor.Foo 1.2.3
";
        let pkgs = parse_table(output, "", None);
        assert!(pkgs.is_empty());
    }
}
