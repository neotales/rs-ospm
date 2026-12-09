//! Verify process arguments and error handling without touching real Cargo state.
#![cfg(feature = "cargo")]
#![cfg(unix)]

mod support;

use neotales_ospm_core::{ActionOptions, Install, IsInstalled, List, PackageName, Remove};
use neotales_ospm_lang_tools::cargo::{Cargo, CargoError};
use support::{FakeCargo, with_retry};

fn package(name: &str) -> PackageName {
    PackageName::new(name).unwrap()
}

#[test]
fn install_and_remove_use_separate_arguments() {
    let fake = FakeCargo::new("", "", 0);
    let cargo = Cargo::with_executable(fake.executable());

    with_retry(|| cargo.install(&package("curl"))).unwrap();
    assert_eq!(fake.args(), vec!["install", "--", "curl"]);

    with_retry(|| cargo.remove(&package("curl"))).unwrap();
    assert_eq!(fake.args(), vec!["uninstall", "--", "curl"]);
}

#[test]
fn install_root_is_passed_to_install_remove_and_list() {
    let fake = FakeCargo::new("", "", 0);
    let root = fake.dir.join("root");
    let root_text = root.to_str().unwrap();
    let cargo = Cargo::with_executable(fake.executable()).with_install_root(root.as_path());

    with_retry(|| cargo.install(&package("curl"))).unwrap();
    assert_eq!(
        fake.args(),
        vec!["install", "--root", root_text, "--", "curl"]
    );

    with_retry(|| cargo.remove(&package("curl"))).unwrap();
    assert_eq!(
        fake.args(),
        vec!["uninstall", "--root", root_text, "--", "curl"]
    );

    with_retry(|| cargo.list_all()).unwrap();
    assert_eq!(fake.args(), vec!["install", "--list", "--root", root_text]);
}

#[test]
fn failed_command_captures_status_and_stderr() {
    let fake = FakeCargo::new("", "error: crate `missing` not found\n", 101);
    let cargo = Cargo::with_executable(fake.executable());

    let error = with_retry(|| cargo.install(&package("missing"))).unwrap_err();
    let message = error.to_string();
    match error {
        CargoError::CommandFailed { status, stderr } => {
            assert_eq!(status.code(), Some(101));
            assert_eq!(stderr, b"error: crate `missing` not found\n");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(message.contains("cargo exited with"));
    assert!(message.contains("crate `missing` not found"));
}

#[test]
fn is_installed_matches_an_exact_crate_name() {
    let fake = FakeCargo::new(
        "ripgrep v14.1.0:\n    rg\ncargo-edit v0.12.2:\n    cargo-add\n    cargo-rm\n",
        "",
        0,
    );
    let cargo = Cargo::with_executable(fake.executable());

    assert!(with_retry(|| cargo.is_installed(&package("ripgrep"))).unwrap());
    assert!(!with_retry(|| cargo.is_installed(&package("rip"))).unwrap());
}

#[test]
fn command_does_not_apply_the_install_root() {
    let fake = FakeCargo::new("", "", 0);
    let root = fake.dir.join("root");
    let cargo = Cargo::with_executable(fake.executable()).with_install_root(root.as_path());

    assert_eq!(cargo.executable(), fake.executable());
    assert_eq!(cargo.install_root(), Some(root.as_path()));
    let command = cargo.command();
    assert_eq!(command.get_program(), fake.executable().as_os_str());
    assert_eq!(command.get_args().count(), 0);
}

#[test]
fn install_with_options_passes_extra_flags_and_fires_exec_logger() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let fake = FakeCargo::new("", "", 0);
    let cargo = Cargo::with_executable(fake.executable());
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_ref = Arc::clone(&seen);
    let expected_prog = fake.executable().to_path_buf();
    let handle = neotales_exec::add_logger(move |view: &neotales_exec::CommandView| {
        if view.program == expected_prog.as_os_str() {
            seen_ref.fetch_add(1, Ordering::SeqCst);
        }
    });

    let options = ActionOptions::new()
        .with_version("1.2.3")
        .with_flags(["--locked", "--no-default-features"]);
    with_retry(|| cargo.install_with_options(&package("ripgrep"), &options)).unwrap();
    handle.detach();

    assert_eq!(
        fake.args(),
        vec![
            "install",
            "--version",
            "1.2.3",
            "--locked",
            "--no-default-features",
            "--",
            "ripgrep"
        ]
    );
    assert!(seen.load(Ordering::SeqCst) >= 1);
}

#[test]
fn remove_rejects_version_and_empty_install_root_fails() {
    let cargo = Cargo::with_executable("/nonexistent/cargo");
    let err = cargo
        .remove_with_options(
            &package("ripgrep"),
            &ActionOptions::new().with_version("1.2.3"),
        )
        .unwrap_err();
    assert!(matches!(err, CargoError::UnsupportedOption(ref k) if k == "version"));

    let empty_root = Cargo::with_executable("/nonexistent/cargo").with_install_root("");
    let err = empty_root
        .install_with_options(&package("ripgrep"), &ActionOptions::default())
        .unwrap_err();
    assert!(matches!(err, CargoError::InvalidOption { ref key, .. } if key == "install_root"));
}
