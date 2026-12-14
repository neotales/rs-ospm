//! Feature-gated MIT Linux package manager CLI backends and dynamic LGPL shim clients.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

#[cfg(feature = "apk-cli")]
#[forbid(unsafe_code)]
pub mod apk_cli;
#[cfg(feature = "apt-native")]
pub mod apt;
#[cfg(feature = "apt-cli")]
#[forbid(unsafe_code)]
pub mod apt_cli;
#[cfg(feature = "aur")]
#[forbid(unsafe_code)]
pub mod aur;
#[cfg(feature = "dnf-cli")]
#[forbid(unsafe_code)]
pub mod dnf_cli;
#[cfg(feature = "flatpak-native")]
pub mod flatpak;
#[cfg(feature = "flatpak-cli")]
#[forbid(unsafe_code)]
pub mod flatpak_cli;
#[cfg(feature = "pacman-native")]
pub mod pacman;
#[cfg(feature = "pacman-cli")]
#[forbid(unsafe_code)]
pub mod pacman_cli;
#[cfg(feature = "rpm-native")]
pub mod rpm;
#[cfg(any(feature = "dnf-cli", feature = "yum-cli"))]
#[forbid(unsafe_code)]
mod rpm_cli;
#[cfg(feature = "yum-cli")]
#[forbid(unsafe_code)]
pub mod yum_cli;
#[cfg(feature = "zypper-cli")]
#[forbid(unsafe_code)]
pub mod zypper_cli;

#[cfg(any(
    feature = "flatpak-native",
    feature = "pacman-native",
    feature = "rpm-native"
))]
/// Returns `true` when `name` is an absolute native library path or a strict
/// bare soname (`lib*.so` with optional numeric version suffixes).
///
/// Relative paths, path separators, `..` components, control characters, and
/// names outside the bare soname pattern are rejected.
pub(crate) fn validate_native_library_path(name: &str) -> bool {
    if name.is_empty() || name.len() > 4096 || name.chars().any(|c| c == '\0' || c.is_control()) {
        return false;
    }
    if std::path::Path::new(name).is_absolute() {
        return true;
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return false;
    }
    let mut parts = name.split('.');
    let Some(stem) = parts.next() else {
        return false;
    };
    if stem.len() <= 3
        || !stem.starts_with("lib")
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    {
        return false;
    }
    if parts.next() != Some("so") {
        return false;
    }
    parts.all(|segment| !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(any(
    feature = "apt-native",
    feature = "flatpak-native",
    feature = "pacman-native",
    feature = "rpm-native"
))]
pub(crate) fn pin_library(
    path: &std::path::Path,
) -> Result<&'static libloading::Library, libloading::Error> {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    static LIBRARIES: OnceLock<Mutex<BTreeMap<PathBuf, &'static libloading::Library>>> =
        OnceLock::new();
    let map = LIBRARIES.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&lib) = guard.get(path) {
        return Ok(lib);
    }
    // SAFETY: Caller supplies a validated absolute path to a trusted native shim.
    let lib = unsafe { libloading::Library::new(path) }?;
    let leaked: &'static libloading::Library = Box::leak(Box::new(lib));
    guard.insert(path.to_path_buf(), leaked);
    Ok(leaked)
}

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) fn bound_capture(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) fn bound_status(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) fn validate_cli_flags(flags: &[String]) -> bool {
    flags.iter().all(|flag| {
        !flag.is_empty()
            && flag.len() <= 512
            && flag.starts_with('-')
            && flag != "-"
            && flag != "--"
            && !flag
                .chars()
                .any(|c| c == '\0' || c.is_control() || c.is_whitespace())
    })
}

/// Sanitize captured stderr bytes with the shared core redactor and size cap.
#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) fn sanitize_stderr(stderr: &[u8]) -> Vec<u8> {
    neotales_ospm_core::sanitize_stderr(&String::from_utf8_lossy(stderr)).into_bytes()
}

#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
const BACKEND_FORBIDDEN_FLAG_CHARS: &str = "&|<>^%!\"";

/// Reject empty, untrimmed, control-containing, or shell-metacharacter flags.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn validate_flags<E>(
    flags: &[String],
    invalid_identifier: impl FnOnce() -> E,
) -> Result<(), E> {
    if !validate_cli_flags(flags)
        || flags.iter().any(|flag| {
            flag.chars()
                .any(|c| BACKEND_FORBIDDEN_FLAG_CHARS.contains(c))
        })
    {
        return Err(invalid_identifier());
    }
    Ok(())
}

/// Validate an optional exact version filter string.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn validate_version_opt<E>(
    version: Option<&str>,
    invalid_identifier: impl FnOnce() -> E,
) -> Result<(), E> {
    if let Some(v) = version
        && (v.trim().is_empty() || v.len() > 128 || v.chars().any(|c| c == '\0' || c.is_control()))
    {
        return Err(invalid_identifier());
    }
    Ok(())
}

/// Reject unknown `QueryOptions::extra` keys.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn reject_extra<E>(
    options: &neotales_ospm_core::QueryOptions,
    unsupported: impl FnOnce(String) -> E,
) -> Result<(), E> {
    if let Some(key) = options.extra.keys().next() {
        return Err(unsupported(key.clone()));
    }
    Ok(())
}

/// Reject unknown `ActionOptions::extra` keys and unsupported action versions.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn reject_action_extra<E>(
    options: &neotales_ospm_core::ActionOptions,
    unsupported: impl FnOnce(String) -> E,
) -> Result<(), E> {
    if let Some(key) = options.extra.keys().next() {
        return Err(unsupported(key.clone()));
    }
    if options.version.is_some() {
        return Err(unsupported("version".to_owned()));
    }
    Ok(())
}

/// Validate a package query against length, trimming, flag-like, and shell metacharacters.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn validate_query<E>(
    query: &str,
    allow_empty: bool,
    invalid_identifier: impl FnOnce() -> E,
) -> Result<(), E> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(invalid_identifier())
        };
    }
    if query.len() > 256
        || query.trim().is_empty()
        || query != query.trim()
        || query == "."
        || query == ".."
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$!".contains(c))
    {
        return Err(invalid_identifier());
    }
    Ok(())
}

/// Check a status-only command result, sanitizing stderr on failure.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn check<E>(
    output: neotales_exec::Output,
    failed: impl FnOnce(std::process::ExitStatus, Vec<u8>) -> E,
) -> Result<(), E> {
    if output.status.success() {
        Ok(())
    } else {
        Err(failed(output.status, sanitize_stderr(&output.stderr)))
    }
}

/// Check a captured-output command result, sanitizing stderr and validating UTF-8 stdout.
#[cfg(any(feature = "apk-cli", feature = "zypper-cli"))]
pub(crate) fn check_capture<E>(
    output: neotales_exec::Output,
    failed: impl FnOnce(std::process::ExitStatus, Vec<u8>) -> E,
    invalid_utf8: impl FnOnce(std::process::ExitStatus) -> E,
) -> Result<String, E> {
    if !output.status.success() {
        return Err(failed(output.status, sanitize_stderr(&output.stderr)));
    }
    String::from_utf8(output.stdout).map_err(|_| invalid_utf8(output.status))
}

#[cfg(any(
    feature = "apk-cli",
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli",
    feature = "zypper-cli"
))]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}

#[cfg(all(
    test,
    any(
        feature = "flatpak-native",
        feature = "pacman-native",
        feature = "rpm-native"
    )
))]
mod tests {
    use super::validate_native_library_path;

    #[test]
    fn validates_absolute_and_bare_soname_native_library_paths() {
        let mut valid = vec![
            "librpm.so.10",
            "libalpm.so.16",
            "libflatpak.so.0",
            "libfoo.so",
            "libstdc++.so.6",
            "libfoo-bar_baz.so.1.2",
        ];
        #[cfg(unix)]
        valid.extend([
            "/usr/lib64/librpm.so.10",
            "/usr/lib/libalpm.so.16",
            "/usr/lib/x86_64-linux-gnu/libflatpak.so.0",
        ]);
        #[cfg(windows)]
        valid.extend([r"C:\Windows\System32\librpm.so.10"]);
        for valid in valid {
            assert!(validate_native_library_path(valid), "{valid:?}");
        }
        for invalid in [
            "",
            ".",
            "..",
            "./evil.so",
            "../librpm.so.10",
            "sub/libfoo.so",
            "sub\\libfoo.so",
            "lib..so",
            "evil.so",
            "lib.so",
            "libfoo.dll",
            "librpm.so.",
            "librpm.so.beta",
            "librpm.so.10;rm",
            "librpm.so.10 ",
            "libfoo bar.so",
        ] {
            assert!(!validate_native_library_path(invalid), "{invalid:?}");
        }
    }
}

#[cfg(all(
    test,
    any(
        feature = "apk-cli",
        feature = "apt-cli",
        feature = "aur",
        feature = "dnf-cli",
        feature = "flatpak-cli",
        feature = "pacman-cli",
        feature = "yum-cli",
        feature = "zypper-cli"
    )
))]
mod cli_flag_tests {
    use super::validate_cli_flags;

    #[test]
    fn accepts_leading_dash_flags_without_whitespace_or_control_characters() {
        let valid = ["--yes", "-f", "--no-install-recommends", "-y"];
        let owned: Vec<String> = valid.iter().map(|flag| (*flag).to_owned()).collect();
        assert!(validate_cli_flags(&owned));
    }

    #[test]
    fn rejects_positional_bare_separator_and_whitespace_or_control_flags() {
        for invalid in [
            "foo", "-", "--", "", " --flag", "--flag ", "--fl ag", "--fl\tag", "--fl\nag",
            "--fl\rag", "--fl\0ag",
        ] {
            assert!(
                !validate_cli_flags(&[invalid.to_owned()]),
                "accepted invalid flag {invalid:?}"
            );
        }
    }
}
