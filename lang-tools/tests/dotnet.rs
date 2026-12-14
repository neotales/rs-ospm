//! Offline process integration tests for `neotales-ospm-dotnet-tool`.
#![cfg(feature = "dotnet")]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update,
};
use neotales_ospm_lang_tools::dotnet::{DotnetError, DotnetTool, DotnetToolScope};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct FakeBin {
    dir: PathBuf,
    exe: PathBuf,
}

impl FakeBin {
    fn new(stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ospm-dotnet-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("dotnet");
        let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat \"$0.stdout\"\nexit 0\n";
        fs::write(&exe, script).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("dotnet.stdout"), stdout).unwrap();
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

fn retry<T>(mut f: impl FnMut() -> Result<T, DotnetError>) -> Result<T, DotnetError> {
    for attempt in 0..20 {
        match f() {
            Err(DotnetError::Io(e)) if e.raw_os_error() == Some(26) && attempt < 19 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            res => return res,
        }
    }
    unreachable!()
}

#[test]
fn dotnet_tool_scopes_install_list_and_search() {
    let list_out = "\
Package Id      Version      Commands
----------------------------------------
dotnetsay       2.1.7        dotnetsay
dotnet-ef       9.0.1        dotnet-ef
";
    let fake = FakeBin::new(list_out);
    let dt = DotnetTool::with_executable(fake.path()).with_scope(DotnetToolScope::Global);
    let pkg = PackageName::new("dotnetsay").unwrap();

    retry(|| dt.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["tool", "install", "--global", "--", "dotnetsay"]
    );

    retry(|| dt.install_version(&pkg, "2.1.7")).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "tool",
            "install",
            "--global",
            "--version",
            "2.1.7",
            "--",
            "dotnetsay"
        ]
    );

    retry(|| dt.update(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["tool", "update", "--global", "--", "dotnetsay"]
    );

    retry(|| dt.remove(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec!["tool", "uninstall", "--global", "--", "dotnetsay"]
    );

    let listed = retry(|| dt.list("", &QueryOptions::default())).unwrap();
    assert_eq!(fake.args(), vec!["tool", "list", "--global"]);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].version, "2.1.7");
    assert_eq!(listed[0].metadata["commands"], "dotnetsay");
    assert!(retry(|| dt.is_installed(&PackageName::new("DotnetSay").unwrap())).unwrap());

    let custom_dir = fake.dir.join("tools");
    let custom = DotnetTool::with_executable(fake.path())
        .with_scope(DotnetToolScope::ToolPath(custom_dir.clone()));
    retry(|| custom.install(&pkg)).unwrap();
    assert_eq!(
        fake.args(),
        vec![
            "tool",
            "install",
            "--tool-path",
            custom_dir.to_str().unwrap(),
            "--",
            "dotnetsay"
        ]
    );

    let search_out = "\
Package ID      Latest Version      Authors      Downloads      Verified
----------------------------------------------------------------------
dotnetsay       2.1.7               dotnet       100000
";
    let fake_search = FakeBin::new(search_out);
    let dt_search = DotnetTool::with_executable(fake_search.path());
    let mut opts = QueryOptions::default();
    opts.extra.insert("take".into(), Box::new(25u32));
    let hits = retry(|| dt_search.search("dotnetsay", &opts)).unwrap();
    assert_eq!(
        fake_search.args(),
        vec!["tool", "search", "--take", "25", "--", "dotnetsay"]
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].version, "2.1.7");
}
