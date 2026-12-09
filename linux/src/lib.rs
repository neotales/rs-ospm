//! Feature-gated MIT Linux package manager CLI backends and dynamic LGPL shim clients.
#![doc = include_str!("../README.md")]

pub use neotales_ospm_core as core;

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
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) const MAX_CLI_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) fn bound_capture(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) fn bound_status(cmd: neotales_exec::Command) -> neotales_exec::Command {
    cmd.max_output_bytes(MAX_CLI_OUTPUT_BYTES)
        .timeout(CLI_TIMEOUT)
}

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) fn validate_cli_flags(flags: &[String]) -> bool {
    flags.iter().all(|flag| {
        !flag.is_empty() && flag.len() <= 512 && !flag.chars().any(|c| c == '\0' || c.is_control())
    })
}

#[cfg(any(
    feature = "apt-cli",
    feature = "aur",
    feature = "dnf-cli",
    feature = "flatpak-cli",
    feature = "pacman-cli",
    feature = "yum-cli"
))]
pub(crate) fn exec_err_to_io(err: neotales_exec::Error) -> std::io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => std::io::Error::other(other),
    }
}
