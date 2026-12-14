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
        })
    }

    pub(crate) fn windows_argument_is_safe(value: &str) -> bool {
        !cfg!(windows) || !contains_windows_cmd_metachar(value)
    }

    pub(crate) fn validate_cli_flag(flag: &str) -> Result<(), &'static str> {
        if flag.trim().is_empty()
            || flag != flag.trim()
            || flag.len() > 512
            || !flag.starts_with('-')
            || flag == "-"
            || flag == "--"
            || flag
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\0')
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
        neotales_ospm_core::sanitize_stderr(&String::from_utf8_lossy(stderr)).into_bytes()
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
