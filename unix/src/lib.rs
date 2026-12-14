//! Feature-gated MIT macOS and BSD package management CLI backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "brew")]
pub mod brew;
#[cfg(feature = "freebsd-pkg")]
pub mod freebsd_pkg;
#[cfg(feature = "freebsd-ports")]
pub mod freebsd_ports;
#[cfg(feature = "macports-cli")]
pub mod macports_cli;
#[cfg(feature = "pkgin")]
pub mod pkgin;

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
pub(crate) const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
pub(crate) fn bound_capture(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
pub(crate) fn bound_status(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
pub(crate) fn validate_cli_flags(flags: &[String]) -> bool {
    flags.iter().all(|flag| {
        !flag.trim().is_empty()
            && flag == flag.trim()
            && flag.len() <= 512
            && flag.starts_with('-')
            && flag != "-"
            && flag != "--"
            && !flag.chars().any(|c| {
                c == '\0'
                    || c.is_control()
                    || c.is_whitespace()
                    || "&|<>^%!\"`;$()'*?{}".contains(c)
            })
    })
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
/// Cap stderr size and strip embedded URL userinfo credentials (`scheme://user:pass@host`).
#[allow(dead_code)]
pub(crate) fn sanitize_stderr(stderr: &[u8]) -> Vec<u8> {
    neotales_ospm_core::sanitize_stderr(&String::from_utf8_lossy(stderr)).into_bytes()
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-pkg",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
