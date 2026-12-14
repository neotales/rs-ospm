//! Offline process integration tests for `neotales-ospm-gem-cli`.
#![cfg(feature = "gem")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update,
};
use neotales_ospm_lang_tools::gem::{Gem, GemError};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-gem-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("gem");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("gem.stdout"), stdout).unwrap();
        Self { dir, exe }
    }

    fn path(&self) -> &Path {
        &self.exe
    }

    fn args(&self) -> Vec<String> {
        fs::read_to_string(format!("{}.args", self.exe.display()))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for FakeBin {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn retry<T>(mut f: impl FnMut() -> Result<T, GemError>) -> Result<T, GemError> {
    for attempt in 0..20 {
        match f() {
            Err(GemError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn gem_operations_and_parsing() {
    let fake = FakeBin::new("*** LOCAL GEMS ***\n\ncolorize (1.1.0)\nbundler (default: 2.5.1)\n");
    let gem = Gem::with_executable(fake.path()).with_user_install(true);
    let pkg = PackageName::new("colorize").unwrap();

    retry(|| gem.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["install", "--user-install", "--no-document", "colorize"]
    );
    assert!(!fake.args().contains(&"--".to_owned()));

    retry(|| gem.install_version(&pkg, "1.1.0")).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "install",
            "--user-install",
            "--no-document",
            "-v",
            "1.1.0",
            "colorize"
        ]
    );
    assert!(!fake.args().contains(&"--".to_owned()));

    retry(|| gem.update(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["update", "--user-install", "--no-document", "colorize"]
    );
    assert!(!fake.args().contains(&"--".to_owned()));

    retry(|| gem.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["uninstall", "--all", "--executables", "colorize"]
    );
    assert!(!fake.args().contains(&"--".to_owned()));

    let listed = retry(|| gem.list("", &QueryOptions::default())).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].version, "1.1.0");
    assert_eq!(listed[1].version, "2.5.1");
    assert!(retry(|| gem.is_installed(&pkg)).unwrap());

    let hits = retry(|| gem.search("colorize", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["search", "--remote", "colorize"]);
    assert!(!fake.args().contains(&"--".to_owned()));
    assert_eq!(hits.len(), 2);

    let multi_fake = FakeBin::new("rake (2.0.0, default: 1.0.0)\n");
    let multi_gem = Gem::with_executable(multi_fake.path());
    let secondary =
        retry(|| multi_gem.list("rake", &QueryOptions::default().with_version("1.0.0"))).unwrap();
    assert_eq!(secondary.len(), 1);
    assert_eq!(secondary[0].name, "rake");
    assert_eq!(secondary[0].version, "1.0.0");
}

#[cfg(unix)]
#[test]
fn targeted_uninstall_and_update_pass_gem_name_without_separator() {
    let dir = std::env::temp_dir().join(format!(
        "ospm-gem-stateful-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("gem");
    // A minimal RubyGems stand-in: a `--` separator discards the package
    // operand and acts on every gem, while omitting `--` targets only the
    // named package.
    let script = r#"#!/bin/sh
printf '%s\n' "$@" > "$0.args"
cmd="$1"
shift
state="$0.state"
saw_separator=0
for arg in "$@"; do
    if [ "$arg" = "--" ]; then saw_separator=1; fi
done
if [ "$cmd" = "uninstall" ]; then
    if [ "$saw_separator" = "1" ]; then
        : > "$state"
    else
        pkg=""
        for arg in "$@"; do
            case "$arg" in -*) ;; *) pkg="$arg" ;; esac
        done
        grep -vx "$pkg" "$state" > "$state.tmp" || true
        mv "$state.tmp" "$state"
    fi
elif [ "$cmd" = "update" ]; then
    if [ "$saw_separator" = "1" ]; then
        printf 'ALL\n' > "$state.updated"
    else
        pkg=""
        for arg in "$@"; do
            case "$arg" in -*) ;; *) pkg="$arg" ;; esac
        done
        printf '%s\n' "$pkg" > "$state.updated"
    fi
fi
exit 0
"#;
    fs::write(&exe, script).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(dir.join("gem.state"), "alpha\nbeta\n").unwrap();

    let gem = Gem::with_executable(&exe);
    let alpha = PackageName::new("alpha").unwrap();
    let beta = PackageName::new("beta").unwrap();

    retry(|| gem.update(&alpha)).unwrap();
    let args = fs::read_to_string(format!("{}.args", exe.display())).unwrap();
    assert!(
        !args.lines().any(|arg| arg == "--"),
        "update must not pass `--`: {args:?}"
    );
    assert_eq!(
        fs::read_to_string(dir.join("gem.state.updated")).unwrap(),
        "alpha\n"
    );

    retry(|| gem.remove(&alpha)).unwrap();
    let args = fs::read_to_string(format!("{}.args", exe.display())).unwrap();
    assert!(
        !args.lines().any(|arg| arg == "--"),
        "uninstall must not pass `--`: {args:?}"
    );
    let remaining = fs::read_to_string(dir.join("gem.state")).unwrap();
    assert_eq!(remaining, "beta\n");
    assert!(!remaining.lines().any(|line| line == "alpha"));
    // The untouched gem is still present and addressable by name.
    retry(|| gem.remove(&beta)).unwrap();
    assert_eq!(fs::read_to_string(dir.join("gem.state")).unwrap(), "");

    let _ = fs::remove_dir_all(&dir);
}
