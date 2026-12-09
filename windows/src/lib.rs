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
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "chocolatey-cli",
    feature = "scoop-cli",
    feature = "winget-cli"
))]
pub(crate) fn validate_cli_flags(flags: &[String], reject_cmd_meta: bool) -> bool {
    flags.iter().all(|flag| {
        !flag.is_empty()
            && flag.len() <= 512
            && !flag.chars().any(|c| {
                c == '\0' || c.is_control() || (reject_cmd_meta && "&|<>^%!\"`\r\n".contains(c))
            })
    })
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
