//! Feature-gated MIT programming-language tool CLI backends.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use neotales_ospm_core as core;

#[cfg(feature = "bun")]
pub mod bun;
#[cfg(feature = "cabal")]
pub mod cabal;
#[cfg(feature = "cargo")]
pub mod cargo;
#[cfg(feature = "composer")]
pub mod composer;
#[cfg(feature = "deno")]
pub mod deno;
#[cfg(feature = "dotnet")]
pub mod dotnet;
#[cfg(feature = "gem")]
pub mod gem;
#[cfg(feature = "go")]
pub mod go;
#[cfg(feature = "jbang")]
pub mod jbang;
#[cfg(feature = "luarocks")]
pub mod luarocks;
#[cfg(feature = "mint")]
pub mod mint;
#[cfg(feature = "mix")]
pub mod mix;
#[cfg(feature = "npm")]
pub mod npm;
#[cfg(feature = "pipx")]
pub mod pipx;
#[cfg(feature = "pnpm")]
pub mod pnpm;
#[cfg(feature = "rv")]
pub mod rv;
#[cfg(feature = "uv")]
pub mod uv;

#[cfg(any(
    feature = "bun",
    feature = "cabal",
    feature = "cargo",
    feature = "composer",
    feature = "deno",
    feature = "dotnet",
    feature = "gem",
    feature = "go",
    feature = "jbang",
    feature = "luarocks",
    feature = "mint",
    feature = "mix",
    feature = "npm",
    feature = "pipx",
    feature = "pnpm",
    feature = "rv",
    feature = "uv",
))]
#[allow(dead_code)]
mod shared {
    use std::ffi::OsStr;
    use std::io;
    use std::process::Stdio;
    use std::time::Duration;

    use neotales_exec::{Command, Output};

    pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
    pub(crate) const MAX_CLI_STDERR_BYTES: usize = 64 * 1024;
    pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(300);

    pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> io::Error {
        match err {
            neotales_exec::Error::Spawn { source, .. }
            | neotales_exec::Error::Wait { source, .. } => source,
            other => io::Error::other(other),
        }
    }

    pub(crate) fn bound_capture(command: Command) -> io::Result<Output> {
        command
            .stdin(Stdio::null())
            .max_output_bytes(MAX_CLI_OUTPUT_BYTES)
            .fail_on_output_limit(true)
            .timeout(CLI_TIMEOUT)
            .output()
            .map_err(exec_err_to_io)
    }

    pub(crate) fn bound_status(command: Command) -> io::Result<Output> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .max_output_bytes(MAX_CLI_OUTPUT_BYTES)
            .fail_on_output_limit(true)
            .timeout(CLI_TIMEOUT)
            .exec()
            .map_err(exec_err_to_io)
    }

    pub(crate) fn contains_windows_cmd_metachar(value: &str) -> bool {
        value.chars().any(|ch| {
            matches!(
                ch,
                '&' | '|' | '<' | '>' | '^' | '%' | '!' | '"' | '\r' | '\n' | '\0'
            )
        })
    }

    pub(crate) fn windows_argument_is_safe(value: &str) -> bool {
        !cfg!(windows) || !contains_windows_cmd_metachar(value)
    }

    pub(crate) fn validate_cli_flag(flag: &str) -> Result<(), &'static str> {
        if flag.trim().is_empty()
            || flag != flag.trim()
            || flag.len() > 512
            || flag.chars().any(|ch| ch.is_control() || ch == '\0')
        {
            return Err("CLI flag contains invalid or control characters");
        }
        if !windows_argument_is_safe(flag) {
            return Err("CLI flag contains characters unsafe for Windows batch wrappers");
        }
        Ok(())
    }

    pub(crate) fn validate_cli_flags_str(flags: &[String]) -> Result<(), &'static str> {
        for flag in flags {
            validate_cli_flag(flag)?;
        }
        Ok(())
    }

    pub(crate) fn validate_cli_flags_os(flags: &[std::ffi::OsString]) -> Result<(), &'static str> {
        for flag in flags {
            validate_cli_flag_os(flag)?;
        }
        Ok(())
    }

    pub(crate) fn validate_cli_flag_os(flag: &OsStr) -> Result<(), &'static str> {
        let Some(text) = flag.to_str() else {
            return Err("CLI flag must be valid UTF-8");
        };
        validate_cli_flag(text)
    }

    /// Cap stderr size and strip embedded URL userinfo credentials (`scheme://user:pass@host`).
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
}

#[cfg(any(
    feature = "bun",
    feature = "cabal",
    feature = "cargo",
    feature = "composer",
    feature = "deno",
    feature = "dotnet",
    feature = "gem",
    feature = "go",
    feature = "jbang",
    feature = "luarocks",
    feature = "mint",
    feature = "mix",
    feature = "npm",
    feature = "pipx",
    feature = "pnpm",
    feature = "rv",
    feature = "uv",
))]
#[allow(unused_imports)]
pub(crate) use shared::{
    CLI_TIMEOUT, bound_capture, bound_status, exec_err_to_io, sanitize_stderr,
    validate_cli_flags_os, validate_cli_flags_str, windows_argument_is_safe,
};
