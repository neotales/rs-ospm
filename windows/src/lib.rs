//! Feature-gated MIT Windows package management, COM API, and installer runners.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

#[cfg(feature = "chocolatey-cli")]
#[forbid(unsafe_code)]
pub mod chocolatey_cli;
#[cfg(feature = "scoop-cli")]
#[forbid(unsafe_code)]
pub mod scoop_cli;
#[cfg(feature = "installers-local")]
#[forbid(unsafe_code)]
pub mod win_installer;
#[cfg(feature = "winget-native")]
pub mod winget;
#[cfg(feature = "winget-cli")]
#[forbid(unsafe_code)]
pub mod winget_cli;

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "installers-local",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "installers-local",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn bound_capture(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn bound_status(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

/// Returns whether `ch` is unsafe inside a Windows `.cmd` or PowerShell argument.
#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn is_windows_cmd_metachar(ch: char) -> bool {
    matches!(
        ch,
        '&' | '|'
            | '<'
            | '>'
            | '^'
            | '%'
            | '!'
            | '"'
            | '`'
            | ';'
            | ','
            | '('
            | ')'
            | '$'
            | '\''
            | '{'
            | '}'
            | '*'
            | '?'
            | '\r'
            | '\n'
            | '\0'
    )
}

/// Validates an extra CLI flag before it is passed to a Windows package manager.
///
/// Rejects whitespace-only or untrimmed values, leading `/` Windows switches,
/// non-flag arguments, and `.cmd`/PowerShell metacharacters.
#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn validate_cli_flags(flags: &[String], _reject_cmd_meta: bool) -> bool {
    flags.iter().all(|flag| {
        !flag.trim().is_empty()
            && flag == flag.trim()
            && flag.len() <= 512
            && flag.starts_with('-')
            && flag != "-"
            && flag != "--"
            && !flag
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || is_windows_cmd_metachar(c))
    })
}

/// Validates a non-empty Windows CLI query or operand (without leading `-`/`/`).
#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn validate_cli_query(query: &str) -> bool {
    !query.is_empty()
        && query.trim() == query
        && query.len() <= 256
        && !query.starts_with(['-', '/'])
        && !query
            .chars()
            .any(|c| c.is_control() || is_windows_cmd_metachar(c))
}

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "installers-local",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
