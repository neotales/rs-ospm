//! End-to-end container tests for the DNF CLI backend.

#![cfg(unix)]

mod common;

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, UpdateSources,
};
use neotales_ospm_linux::dnf_cli::Dnf;

const DNF_IMAGE: &str = "fedora";
const DNF_TAG: &str = "41";

#[test]
fn dnf_container_lifecycle() {
    if !common::opt_in_enabled("dnf_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container(DNF_IMAGE, DNF_TAG);
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(dir.path(), "dnf", container.id(), "dnf", &[]);
    let dnf = Dnf::with_executable(&wrapper).with_assume_yes(true);

    dnf.update_sources()
        .expect("dnf makecache should succeed in fedora container");

    let search = dnf
        .search("ed", &QueryOptions::default())
        .expect("dnf search ed");
    assert!(
        search
            .iter()
            .any(|p| p.name == "ed" || p.name.starts_with("ed.")),
        "expected `ed` in dnf search results, got: {search:?}"
    );

    let pkg = PackageName::new("ed").expect("valid pkg");
    assert!(!dnf.is_installed(&pkg).expect("is_installed before install"));
    dnf.install(&pkg).expect("dnf install -y ed");
    assert!(
        dnf.is_installed(&pkg).expect("is_installed"),
        "expected `ed` to be installed"
    );

    let installed = dnf.list("", &QueryOptions::default()).expect("dnf list");
    assert!(
        installed
            .iter()
            .any(|p| p.name == "ed" || p.name.starts_with("ed.")),
        "expected `ed` in dnf installed list"
    );

    dnf.remove(&pkg).expect("dnf remove -y ed");
    assert!(
        !dnf.is_installed(&pkg).expect("is_installed after remove"),
        "expected `ed` to be removed"
    );
}
