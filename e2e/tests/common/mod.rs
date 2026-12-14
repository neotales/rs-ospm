#![cfg(unix)]
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use testcontainers::core::WaitFor;
use testcontainers::runners::SyncRunner;
use testcontainers::{Container, GenericImage, ImageExt};

pub const OPT_IN: &str = "NEOTALES_OSPM_E2E";

/// Returns `true` when container E2E tests are enabled, or prints a skip notice.
pub fn opt_in_enabled(test_name: &str) -> bool {
    if std::env::var(OPT_IN).as_deref() == Ok("1") {
        assert!(
            docker_ready(),
            "{OPT_IN} is set, but `docker info` failed; start Docker or unset {OPT_IN}"
        );
        true
    } else {
        eprintln!(
            "skipping {test_name}: set {OPT_IN}=1 with Docker available to run container e2e"
        );
        false
    }
}

fn docker_ready() -> bool {
    Command::new("docker")
        .args(["info", "--format", "{{.ServerVersion}}"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Starts a disposable `sleep infinity` container that cleans up on drop.
pub fn start_sleep_container(image: &str, tag: &str) -> Container<GenericImage> {
    GenericImage::new(image, tag)
        .with_wait_for(WaitFor::seconds(1))
        .with_cmd(["sleep", "infinity"])
        .start()
        .unwrap_or_else(|e| panic!("failed to start container {image}:{tag}: {e}"))
}

/// Runs a POSIX shell command inside a running container and asserts exit 0.
pub fn exec_shell(container_id: &str, script: &str) -> String {
    let out = Command::new("docker")
        .args(["exec", container_id, "sh", "-lc", script])
        .output()
        .expect("spawn docker exec");
    assert!(
        out.status.success(),
        "container setup failed ({}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Writes an executable POSIX wrapper script forwarding arguments into `docker exec`.
pub fn write_wrapper(
    dir: &Path,
    script_name: &str,
    container_id: &str,
    container_program: &str,
    env_vars: &[(&str, &str)],
) -> PathBuf {
    let path = dir.join(script_name);
    let mut env_args = String::new();
    for (k, v) in env_vars {
        let escaped = v.replace('\'', "'\\''");
        env_args.push_str(&format!(" -e {k}='{escaped}'"));
    }
    let body = format!(
        "#!/bin/sh\nexec docker exec{env_args} {container_id} {container_program} \"$@\"\n"
    );
    fs::write(&path, body).expect("write wrapper script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod wrapper");
    path
}
