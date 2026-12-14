//! Host-runner verification tests for non-Linux CI environments (`windows-latest` and `macos-latest`).
//!
//! Gated behind `NEOTALES_OSPM_HOST_E2E=1` so ordinary `cargo test` passes without invoking system
//! package managers. On GitHub Actions runners these exercise real read-only queries against
//! preinstalled tools without mutating machine state.

use std::process::Command;

const OPT_IN: &str = "NEOTALES_OSPM_HOST_E2E";

fn enabled(test_name: &str) -> bool {
    if std::env::var(OPT_IN).as_deref() == Ok("1") {
        true
    } else {
        eprintln!("skipping {test_name}: set {OPT_IN}=1 to run host runner checks");
        false
    }
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(windows)]
#[test]
fn windows_runner_chocolatey_and_winget_readonly() {
    if !enabled("windows_runner_chocolatey_and_winget_readonly") {
        return;
    }

    use neotales_ospm_core::{List, QueryOptions, Search};
    use neotales_ospm_windows::chocolatey_cli::Chocolatey;
    use neotales_ospm_windows::winget::{WingetComError, WingetNative};
    use neotales_ospm_windows::winget_cli::Winget;

    match WingetNative::connect() {
        Ok(native) => {
            let class = native.runtime_class_name().unwrap_or_default();
            eprintln!("winget COM connected cleanly: {class}");
        }
        Err(WingetComError::ClassNotRegistered | WingetComError::AccessDenied) => {
            eprintln!("winget COM server unavailable in current CI runner session");
        }
        Err(err) => panic!("unexpected WingetNative COM error: {err}"),
    }

    assert!(
        command_succeeds("choco", &["--version"]),
        "{OPT_IN}=1 requires the `choco` host runner tool on Windows"
    );
    let choco = Chocolatey::new();
    let installed = choco
        .list("", &QueryOptions::default())
        .expect("choco list");
    assert!(
        !installed.is_empty(),
        "expected choco installed packages on Windows runner"
    );
    let _ = choco
        .search("7zip", &QueryOptions::default())
        .expect("choco search 7zip");

    assert!(
        command_succeeds("winget", &["--version"]),
        "{OPT_IN}=1 requires the `winget` host runner tool on Windows"
    );
    let winget = Winget::new()
        .with_accept_agreements(true)
        .with_disable_interactivity(true);
    let listed = winget
        .list("", &QueryOptions::default())
        .expect("winget list");
    assert!(
        !listed.is_empty(),
        "expected winget installed packages on Windows runner"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_runner_tools_readonly() {
    if !enabled("macos_runner_tools_readonly") {
        return;
    }

    use neotales_ospm_core::{List, QueryOptions};
    use neotales_ospm_unix::brew::Brew;
    use neotales_ospm_unix::macports_cli::MacPorts;

    assert!(
        command_succeeds("brew", &["--version"]),
        "{OPT_IN}=1 requires the preinstalled `brew` host runner tool on macOS"
    );
    let brew = Brew::new();
    let _ = brew.installed().expect("brew installed");

    let macports_opt_in = std::env::var("NEOTALES_OSPM_MACPORTS_E2E").as_deref() == Ok("1");
    if macports_opt_in || command_succeeds("port", &["version"]) {
        assert!(
            command_succeeds("port", &["version"]),
            "NEOTALES_OSPM_MACPORTS_E2E=1 requires the `port` (MacPorts) host runner tool on macOS"
        );
        let port = MacPorts::new();
        let _ = port
            .list("", &QueryOptions::default())
            .expect("port installed");
    }
}

#[test]
fn host_runner_probe_compiles_on_all_platforms() {
    let _ = enabled("host_runner_probe_compiles_on_all_platforms");
    let _ = command_succeeds("definitely-not-installed-vaelget-probe", &["--version"]);
}
