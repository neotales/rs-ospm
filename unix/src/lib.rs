//! Feature-gated MIT macOS and BSD package management CLI backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "brew")]
pub mod brew;
#[cfg(feature = "freebsd-ports")]
pub mod freebsd_ports;
#[cfg(feature = "macports-cli")]
pub mod macports_cli;
#[cfg(feature = "pkgin")]
pub mod pkgin;

#[cfg(any(
    feature = "brew",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
#[cfg(any(
    feature = "brew",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
pub(crate) const MAX_CLI_STDERR_BYTES: usize = 64 * 1024;
#[cfg(any(
    feature = "brew",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
pub(crate) const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(any(
    feature = "brew",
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
            && !flag.chars().any(|c| c == '\0' || c.is_control())
    })
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
/// Cap stderr size and strip embedded URL userinfo credentials (`scheme://user:pass@host`).
#[allow(dead_code)]
pub(crate) fn sanitize_stderr(stderr: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stderr);
    let redacted = redact_url_credentials(&text);
    let bytes = redacted.as_bytes();
    if bytes.len() <= MAX_CLI_STDERR_BYTES {
        return bytes.to_vec();
    }
    let mut end = MAX_CLI_STDERR_BYTES;
    while end > 0 && !redacted.is_char_boundary(end) {
        end -= 1;
    }
    bytes[..end].to_vec()
}

#[cfg(any(
    feature = "brew",
    feature = "freebsd-ports",
    feature = "macports-cli",
    feature = "pkgin"
))]
#[allow(dead_code)]
fn redact_url_credentials(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let authority_start = scheme_pos + 3;
        out.push_str(&rest[..authority_start]);
        rest = &rest[authority_start..];
        let authority_end = rest
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '"' | '\'' | '<' | '>')
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            out.push_str("[REDACTED]@");
            out.push_str(&authority[at_pos + 1..]);
        } else {
            out.push_str(authority);
        }
        rest = &rest[authority_end..];
    }
    out.push_str(rest);
    out
}

#[cfg(any(
    feature = "brew",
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
