//! Shared process-based DNF/YUM helpers to avoid logic duplication.
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output};
use neotales_ospm_core::{ActionOptions, Package, PackageName, QueryOptions};

use crate::{bound_capture, bound_status, exec_err_to_io, sanitize_stderr, validate_cli_flags};

pub(crate) enum RpmCliError {
    Io(std::io::Error),
    InvalidQuery,
    UnsupportedOption(String),
    CommandFailed { status: ExitStatus, stderr: Vec<u8> },
}

pub(crate) fn reject_extra(options: &QueryOptions) -> Result<(), RpmCliError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(RpmCliError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

pub(crate) fn reject_action_extra(options: &ActionOptions) -> Result<(), RpmCliError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(RpmCliError::UnsupportedOption(key.clone()));
    }
    if options.version.is_some() {
        return Err(RpmCliError::UnsupportedOption("version".to_owned()));
    }
    Ok(())
}

pub(crate) fn validate_flags(flags: &[String]) -> Result<(), RpmCliError> {
    if !validate_cli_flags(flags) {
        return Err(RpmCliError::InvalidQuery);
    }
    Ok(())
}

pub(crate) fn validate_query(query: &str, allow_empty: bool) -> Result<(), RpmCliError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(RpmCliError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query == "."
        || query == ".."
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(RpmCliError::InvalidQuery);
    }
    Ok(())
}

pub(crate) fn validate_version_opt(version: Option<&str>) -> Result<(), RpmCliError> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(RpmCliError::InvalidQuery);
    }
    Ok(())
}

pub(crate) fn run_mutating(
    executable: &Path,
    verb: &str,
    assume_yes: bool,
    options: &ActionOptions,
    args: &[&str],
) -> Result<(), RpmCliError> {
    reject_action_extra(options)?;
    validate_flags(&options.flags)?;
    let mut cmd = Command::new(executable).arg(verb);
    if assume_yes {
        cmd = cmd.arg("-y");
    }
    // DNF5 rejects `--` after subcommands; operands are validated to never
    // start with `-` (PackageName validation), so no separator is needed.
    cmd = bound_status(
        cmd.args(&options.flags)
            .args(args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped()),
    );
    check(
        cmd.exec()
            .map_err(|err| RpmCliError::Io(exec_err_to_io(err)))?,
    )
}

pub(crate) fn run_makecache(executable: &Path, options: &ActionOptions) -> Result<(), RpmCliError> {
    reject_action_extra(options)?;
    validate_flags(&options.flags)?;
    let output = bound_status(
        Command::new(executable)
            .arg("makecache")
            .args(&options.flags)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped()),
    )
    .exec()
    .map_err(|err| RpmCliError::Io(exec_err_to_io(err)))?;
    check(output)
}

pub(crate) fn run_install_file(
    executable: &Path,
    assume_yes: bool,
    path: &Path,
    options: &ActionOptions,
) -> Result<(), RpmCliError> {
    reject_action_extra(options)?;
    validate_flags(&options.flags)?;
    let abs = std::fs::canonicalize(path).map_err(RpmCliError::Io)?;
    let mut cmd = Command::new(executable).arg("install");
    if assume_yes {
        cmd = cmd.arg("-y");
    }
    // `canonicalize` yields an absolute path starting with `/`, so the operand
    // can never be parsed as an option without a `--` separator.
    cmd = bound_status(
        cmd.args(&options.flags)
            .arg(abs)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped()),
    );
    check(
        cmd.exec()
            .map_err(|err| RpmCliError::Io(exec_err_to_io(err)))?,
    )
}

pub(crate) fn text_output(
    executable: &Path,
    args: &[&str],
    flags: &[String],
    tail: Option<&str>,
) -> Result<String, RpmCliError> {
    validate_flags(flags)?;
    let mut cmd = Command::new(executable).args(args).args(flags);
    if let Some(arg) = tail {
        // Callers validate `arg` to reject leading `-`; DNF5 rejects `--`.
        cmd = cmd.arg(arg);
    }
    let output = bound_capture(cmd.env("LC_ALL", "C").stdin(Stdio::null()))
        .output()
        .map_err(|err| RpmCliError::Io(exec_err_to_io(err)))?;
    check_capture(output)
}

pub(crate) fn list_installed(
    executable: &Path,
    list_args: &[&str],
    skip_prefixes: &[&str],
    query: &str,
    options: &QueryOptions,
) -> Result<Vec<Package>, RpmCliError> {
    reject_extra(options)?;
    validate_query(query, true)?;
    validate_version_opt(options.version.as_deref())?;
    let tail = (!query.is_empty()).then_some(query);
    let stdout = match text_output(executable, list_args, &options.flags, tail) {
        Ok(out) => out,
        Err(RpmCliError::CommandFailed { stderr, .. })
            if String::from_utf8_lossy(&stderr)
                .to_ascii_lowercase()
                .contains("no matching") =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e),
    };
    Ok(parse_output(
        &stdout,
        query,
        options.version.as_deref(),
        true,
        skip_prefixes,
    ))
}

pub(crate) fn search_packages(
    executable: &Path,
    skip_prefixes: &[&str],
    query: &str,
    options: &QueryOptions,
) -> Result<Vec<Package>, RpmCliError> {
    reject_extra(options)?;
    if options.version.is_some() {
        return Err(RpmCliError::UnsupportedOption("version".to_owned()));
    }
    validate_query(query, false)?;
    let stdout = match text_output(executable, &["search"], &options.flags, Some(query)) {
        Ok(out) => out,
        Err(RpmCliError::CommandFailed { stderr, .. })
            if String::from_utf8_lossy(&stderr)
                .to_ascii_lowercase()
                .contains("no matches found") =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e),
    };
    Ok(parse_output(&stdout, query, None, false, skip_prefixes))
}

pub(crate) fn matches_package_arch(pkg_name: &str, package: &PackageName) -> bool {
    pkg_name == package.as_str()
        || pkg_name
            .rsplit_once('.')
            .is_some_and(|(base, arch)| base == package.as_str() && !arch.is_empty())
}

fn parse_output(
    stdout: &str,
    query: &str,
    wanted_ver: Option<&str>,
    has_version_col: bool,
    skip_prefixes: &[&str],
) -> Vec<Package> {
    let q_lower = query.trim().to_ascii_lowercase();
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed
                .chars()
                .all(|c| c == '-' || c == '=' || c.is_whitespace())
            || trimmed.starts_with("Last metadata")
            || trimmed.starts_with("No matches")
            || skip_prefixes.iter().any(|p| trimmed.starts_with(p))
        {
            continue;
        }
        if has_version_col {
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
        } else {
            let (raw_name, desc) = match trimmed.split_once(" : ") {
                Some((n, d)) => (n.trim(), Some(d.trim())),
                None => (trimmed.split_whitespace().next().unwrap_or(""), None),
            };
            let name = raw_name.trim_end_matches(':').trim();
            if name.is_empty() || name.contains(' ') {
                continue;
            }
            let matches_query = q_lower.is_empty()
                || name.to_ascii_lowercase().contains(&q_lower)
                || desc.is_some_and(|d| d.to_ascii_lowercase().contains(&q_lower));
            if !matches_query {
                continue;
            }
            let mut metadata = BTreeMap::new();
            if let Some(d) = desc
                && !d.is_empty()
            {
                metadata.insert("description".to_owned(), d.to_owned());
            }
            pkgs.push(Package {
                name: name.to_owned(),
                version: String::new(),
                metadata,
            });
        }
    }
    pkgs
}

fn check(output: Output) -> Result<(), RpmCliError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(RpmCliError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, RpmCliError> {
    if !output.status.success() {
        return Err(RpmCliError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| RpmCliError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 stdout".to_vec(),
    })
}
