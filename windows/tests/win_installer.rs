//! Planning, exit-code, SHA-256 verification, and portable extraction tests for `neotales-ospm-win-installer`.

#![cfg(feature = "installers-local")]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use neotales_ospm_windows::win_installer::{
    Error, ExitOutcome, InstallMode, InstallRequest, InstallScope, InstallerKind, PortableConfig,
    WinInstaller, classify_exit_code, detect_kind_from_path, plan_install, plan_uninstall_msi,
    plan_uninstall_squirrel, plan_uninstall_wix_burn,
};
use sha2::{Digest, Sha256};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// A temporary directory whose path is canonicalized so ancestor checks pass
/// on hosts where the system temp directory is reached through a symlink
/// (for example `/var` -> `/private/var` on macOS).
struct TestDir {
    _inner: tempfile::TempDir,
    path: PathBuf,
}

impl TestDir {
    fn path(&self) -> &Path {
        &self.path
    }
}

fn test_dir() -> TestDir {
    let inner = tempfile::tempdir().unwrap();
    let path = inner.path().canonicalize().unwrap();
    TestDir {
        _inner: inner,
        path,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[test]
fn detects_unambiguous_extensions_only() {
    assert_eq!(
        detect_kind_from_path(Path::new("app.msi")),
        Some(InstallerKind::Msi)
    );
    assert_eq!(
        detect_kind_from_path(Path::new("app.MSIX")),
        Some(InstallerKind::Msix)
    );
    assert_eq!(
        detect_kind_from_path(Path::new("app.appxbundle")),
        Some(InstallerKind::Appx)
    );
    assert_eq!(
        detect_kind_from_path(Path::new("app-1.0-full.nupkg")),
        Some(InstallerKind::Squirrel)
    );
    assert_eq!(detect_kind_from_path(Path::new("setup.exe")), None);
}

#[test]
fn plans_standard_and_portable_installers() {
    let dir = test_dir();
    let abs_target = dir.path().join("install target");
    let msi_path = dir.path().join("tool.msi");

    // MSI standard per-user with custom directory property
    let msi_std = InstallRequest::new(InstallerKind::Msi)
        .with_scope(InstallScope::User)
        .with_target_dir(&abs_target)
        .with_target_dir_property("INSTALLDIR")
        .with_property("ARPSYSTEMCOMPONENT", "1");
    let plan = plan_install(&msi_path, &msi_std).unwrap().unwrap();
    assert!(plan.args.contains(&"/i".to_owned()));
    assert!(plan.args.contains(&"MSIINSTALLPERUSER=1".to_owned()));
    assert!(
        plan.args
            .contains(&format!("INSTALLDIR={}", abs_target.display()))
    );
    assert!(plan.args.contains(&"ARPSYSTEMCOMPONENT=1".to_owned()));

    // MSI portable (/a admin install)
    let msi_portable = InstallRequest::new(InstallerKind::Msi)
        .with_mode(InstallMode::Portable(PortableConfig::new(&abs_target)));
    let a_plan = plan_install(&msi_path, &msi_portable).unwrap().unwrap();
    assert_eq!(a_plan.args[0], "/a");
    assert!(a_plan.args.contains(&"/qn".to_owned()));
    assert!(
        a_plan
            .args
            .contains(&format!("TARGETDIR={}", abs_target.display()))
    );

    // NSIS requires absolute path & sets nsis_raw_target_dir strictly last
    let exe_path = dir.path().join("setup.exe");
    let nsis_rel = InstallRequest::new(InstallerKind::Nsis).with_target_dir("relative/dir");
    assert!(matches!(
        plan_install(&exe_path, &nsis_rel),
        Err(Error::Invalid(_))
    ));
    let nsis_ok = InstallRequest::new(InstallerKind::Nsis).with_target_dir(&abs_target);
    let nsis_plan = plan_install(&exe_path, &nsis_ok).unwrap().unwrap();
    assert_eq!(nsis_plan.args, vec!["/S"]);
    assert_eq!(
        nsis_plan.nsis_raw_target_dir.as_deref(),
        Some(abs_target.as_path())
    );

    // Inno Setup portable includes /CURRENTUSER /NOICONS /DIR=
    let inno_port = InstallRequest::new(InstallerKind::InnoSetup)
        .with_mode(InstallMode::Portable(PortableConfig::new(&abs_target)));
    let inno_plan = plan_install(&exe_path, &inno_port).unwrap().unwrap();
    assert!(inno_plan.args.contains(&"/VERYSILENT".to_owned()));
    assert!(inno_plan.args.contains(&"/CURRENTUSER".to_owned()));
    assert!(inno_plan.args.contains(&"/NOICONS".to_owned()));
    assert!(
        inno_plan
            .args
            .contains(&format!("/DIR={}", abs_target.display()))
    );

    // Squirrel & MSIX reject target_dir in standard mode
    let sq_bad = InstallRequest::new(InstallerKind::Squirrel).with_target_dir(&abs_target);
    assert!(matches!(
        plan_install(&exe_path, &sq_bad),
        Err(Error::UnsupportedOption(_))
    ));
    let msix_bad = InstallRequest::new(InstallerKind::Msix).with_target_dir(&abs_target);
    assert!(matches!(
        plan_install(Path::new("app.msix"), &msix_bad),
        Err(Error::UnsupportedOption(_))
    ));

    // Uninstall helpers
    let product_code = "{12345678-1234-1234-1234-123456789ABC}";
    assert_eq!(
        plan_uninstall_msi(product_code, None, None).unwrap().args[..3],
        ["/x", product_code, "/qn"]
    );
    for invalid in ["/x", "-x", "{1234}", "not-a-guid", "setup.exe", ""] {
        assert!(
            matches!(
                plan_uninstall_msi(invalid, None, None),
                Err(Error::Invalid(_))
            ),
            "accepted invalid uninstall target {invalid:?}"
        );
    }
    assert_eq!(
        plan_uninstall_wix_burn(&exe_path, None).unwrap().args,
        vec!["/uninstall", "/quiet", "/norestart"]
    );
    assert_eq!(
        plan_uninstall_squirrel(&exe_path).args,
        vec!["--uninstall", "-s"]
    );
}

#[test]
fn classifies_windows_installer_exit_codes() {
    assert_eq!(
        classify_exit_code(InstallerKind::Msi, 0, &[], &[], vec![]).unwrap(),
        ExitOutcome::Success
    );
    assert_eq!(
        classify_exit_code(InstallerKind::Msi, 3010, &[], &[], vec![]).unwrap(),
        ExitOutcome::RebootRequired
    );
    assert_eq!(
        classify_exit_code(InstallerKind::WixBurn, 1641, &[], &[], vec![]).unwrap(),
        ExitOutcome::RebootInitiated
    );
    assert!(matches!(
        classify_exit_code(InstallerKind::Msi, 1602, &[], &[], vec![]),
        Err(Error::UserCancelled(1602))
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Msi, 1603, &[], &[], vec![]),
        Err(Error::FatalInstallError { code: 1603, .. })
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Msi, 1618, &[], &[], vec![]),
        Err(Error::AnotherInstallInProgress)
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Msi, 1625, &[], &[], vec![]),
        Err(Error::PolicyProhibited)
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Msi, 1638, &[], &[], vec![]),
        Err(Error::AnotherVersionInstalled)
    ));
    match classify_exit_code(InstallerKind::InnoSetup, 8, &[], &[], vec![]) {
        Err(Error::FatalInstallError {
            code: 8, detail, ..
        }) => {
            assert!(detail.contains("restart"), "detail was {detail:?}");
        }
        other => panic!("expected FatalInstallError for Inno exit 8, got {other:?}"),
    }
    assert!(matches!(
        classify_exit_code(InstallerKind::InnoSetup, 2, &[], &[], vec![]),
        Err(Error::UserCancelled(2))
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Nsis, 1, &[], &[], vec![]),
        Err(Error::UserCancelled(1))
    ));
    assert!(matches!(
        classify_exit_code(InstallerKind::Nsis, 2, &[], &[], vec![]),
        Err(Error::FatalInstallError { code: 2, .. })
    ));
}

#[test]
fn inno_restart_exit_code_8_cannot_be_overridden() {
    for (success, reboot) in [
        (vec![8], Vec::new()),
        (Vec::new(), vec![8]),
        (vec![8], vec![8]),
    ] {
        let result = classify_exit_code(InstallerKind::InnoSetup, 8, &success, &reboot, Vec::new());
        assert!(
            matches!(
                result,
                Err(Error::FatalInstallError {
                    code: 8,
                    detail,
                    ..
                }) if detail.contains("restart")
            ),
            "extra success={success:?} reboot={reboot:?} yielded {result:?}"
        );
    }
}

#[test]
fn extracts_msix_and_squirrel_nupkg_portably_with_sha256_and_zip_slip_guards() {
    let dir = test_dir();
    let installer = WinInstaller::offline();

    // 1. Valid MSIX archive extracts payload files and skips signature/blockmap metadata
    let msix_file = dir.path().join("sample.msix");
    {
        let f = fs::File::create(&msix_file).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("[Content_Types].xml", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"<Types/>").unwrap();
        zw.start_file("AppxBlockMap.xml", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"<BlockMap/>").unwrap();
        zw.start_file("bin/app.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"MZ-APP").unwrap();
        zw.finish().unwrap();
    }
    let msix_bytes = fs::read(&msix_file).unwrap();
    let msix_sha = sha256_hex(&msix_bytes);

    let bad_sha = "0".repeat(64);
    let out_dir = dir.path().join("msix-portable");
    let req = InstallRequest::new(InstallerKind::Msix)
        .with_mode(InstallMode::Portable(PortableConfig::new(&out_dir)));
    assert!(matches!(
        installer.install_local(&msix_file, &bad_sha, &req),
        Err(Error::ChecksumMismatch { .. })
    ));

    let res = installer
        .install_local(&msix_file, &msix_sha, &req)
        .unwrap();
    assert!(res.mode_portable);
    assert_eq!(res.extracted_files, 1);
    assert_eq!(fs::read(out_dir.join("bin/app.exe")).unwrap(), b"MZ-APP");
    assert!(!out_dir.join("AppxBlockMap.xml").exists());

    // 2. Valid Squirrel .nupkg strips `lib/<tfm>/` prefix cleanly
    let nupkg_file = dir.path().join("app-1.0.0-full.nupkg");
    {
        let f = fs::File::create(&nupkg_file).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("app.nuspec", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"<package/>").unwrap();
        zw.start_file("lib/net45/mytool.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"MZ-SQUIRREL").unwrap();
        zw.finish().unwrap();
    }
    let sq_sha = sha256_hex(&fs::read(&nupkg_file).unwrap());
    let sq_out = dir.path().join("sq-portable");
    let sq_req = InstallRequest::new(InstallerKind::Squirrel)
        .with_mode(InstallMode::Portable(PortableConfig::new(&sq_out)));
    let sq_res = installer
        .install_local(&nupkg_file, &sq_sha, &sq_req)
        .unwrap();
    assert_eq!(sq_res.extracted_files, 1);
    assert_eq!(fs::read(sq_out.join("mytool.exe")).unwrap(), b"MZ-SQUIRREL");

    // 3. Path traversal inside ZIP archive is rejected
    let evil_msix = dir.path().join("evil.msix");
    {
        let f = fs::File::create(&evil_msix).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("../escape.txt", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"pwn").unwrap();
        zw.finish().unwrap();
    }
    let evil_sha = sha256_hex(&fs::read(&evil_msix).unwrap());
    let evil_req = InstallRequest::new(InstallerKind::Msix).with_mode(InstallMode::Portable(
        PortableConfig::new(dir.path().join("evil-out")),
    ));
    assert!(matches!(
        installer.install_local(&evil_msix, &evil_sha, &evil_req),
        Err(Error::Zip(_))
    ));
}

#[cfg(unix)]
#[test]
fn executes_staged_installer_copy_and_classifies_inno_restart_code_as_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = test_dir();
    let seen = dir.path().join("seen-path");
    let script = dir.path().join("inno-mock.exe");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s' \"$0\" > \"{}\"\nexit 8\n",
            seen.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let sha = sha256_hex(&fs::read(&script).unwrap());
    let installer = WinInstaller::offline();
    let target = dir.path().join("portable-app");
    let req = InstallRequest::new(InstallerKind::InnoSetup)
        .with_mode(InstallMode::Portable(PortableConfig::new(&target)));

    let error = installer.install_local(&script, &sha, &req).unwrap_err();
    match error {
        Error::FatalInstallError { code: 8, .. } => {}
        other => panic!("expected FatalInstallError(8), got {other:?}"),
    }
    let executed = fs::read_to_string(&seen).unwrap();
    assert_ne!(executed, script.to_string_lossy());
    assert!(executed.ends_with(".exe"), "staged path was {executed}");

    let ok_script = dir.path().join("ok-mock.exe");
    fs::write(
        &ok_script,
        format!(
            "#!/bin/sh\nprintf '%s' \"$0\" > \"{}\"\nexit 0\n",
            seen.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();
    let ok_sha = sha256_hex(&fs::read(&ok_script).unwrap());
    let outcome = installer.install_local(&ok_script, &ok_sha, &req).unwrap();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.exit_outcome, ExitOutcome::Success);
    let staged_executed = fs::read_to_string(&seen).unwrap();
    assert_ne!(staged_executed, ok_script.to_string_lossy());
}

#[test]
fn install_local_rejects_relative_paths_before_verification() {
    let installer = WinInstaller::offline();
    let req = InstallRequest::new(InstallerKind::Msi);
    let error = installer
        .install_local(Path::new("relative.msi"), &"0".repeat(64), &req)
        .unwrap_err();
    assert!(matches!(error, Error::Invalid(_)));
}

#[test]
fn portable_extraction_rejects_empty_and_unsupported_layout_archives() {
    let dir = test_dir();
    let installer = WinInstaller::offline();

    let empty = dir.path().join("empty.msix");
    {
        let f = fs::File::create(&empty).unwrap();
        let zw = ZipWriter::new(f);
        zw.finish().unwrap();
    }
    let empty_sha = sha256_hex(&fs::read(&empty).unwrap());
    let empty_req = InstallRequest::new(InstallerKind::Msix).with_mode(InstallMode::Portable(
        PortableConfig::new(dir.path().join("empty-out")),
    ));
    assert!(matches!(
        installer.install_local(&empty, &empty_sha, &empty_req),
        Err(Error::Zip(_))
    ));

    let unsupported = dir.path().join("layout.nupkg");
    {
        let f = fs::File::create(&unsupported).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("bin/tool.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"payload").unwrap();
        zw.finish().unwrap();
    }
    let unsupported_sha = sha256_hex(&fs::read(&unsupported).unwrap());
    let unsupported_req = InstallRequest::new(InstallerKind::Squirrel).with_mode(
        InstallMode::Portable(PortableConfig::new(dir.path().join("layout-out"))),
    );
    assert!(matches!(
        installer.install_local(&unsupported, &unsupported_sha, &unsupported_req),
        Err(Error::Zip(_))
    ));
}

#[cfg(unix)]
#[test]
fn portable_extraction_rejects_symlink_directory_traversal() {
    use std::os::unix::fs::symlink;

    let dir = test_dir();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let target = dir.path().join("target");
    fs::create_dir_all(&target).unwrap();
    symlink(&outside, target.join("link")).unwrap();

    let archive = dir.path().join("evil.msix");
    {
        let f = fs::File::create(&archive).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("link/escape.txt", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"escaped").unwrap();
        zw.finish().unwrap();
    }
    let sha = sha256_hex(&fs::read(&archive).unwrap());
    let req = InstallRequest::new(InstallerKind::Msix)
        .with_mode(InstallMode::Portable(PortableConfig::new(&target)));
    let installer = WinInstaller::offline();
    assert!(matches!(
        installer.install_local(&archive, &sha, &req),
        Err(Error::Zip(_))
    ));
    assert!(!outside.join("escape.txt").exists());
}

#[test]
fn powershell_plan_avoids_interpolation_and_portable_rejects_reserved_and_case_collisions() {
    let dir = test_dir();
    let tricky_path = dir.path().join("app'; Calc #.msix");
    let plan = plan_install(&tricky_path, &InstallRequest::new(InstallerKind::Msix))
        .unwrap()
        .unwrap();
    assert!(!plan.args[3].contains("Calc"));
    assert!(plan.args[3].contains("FromBase64String"));

    let installer = WinInstaller::offline();
    let reserved = dir.path().join("reserved.msix");
    {
        let f = fs::File::create(&reserved).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("CON.txt", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"bad").unwrap();
        zw.finish().unwrap();
    }
    let reserved_sha = sha256_hex(&fs::read(&reserved).unwrap());
    let req = InstallRequest::new(InstallerKind::Msix).with_mode(InstallMode::Portable(
        PortableConfig::new(dir.path().join("r")),
    ));
    assert!(matches!(
        installer.install_local(&reserved, &reserved_sha, &req),
        Err(Error::Zip(_))
    ));

    let dup = dir.path().join("dup.msix");
    {
        let f = fs::File::create(&dup).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("bin/Tool.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"1").unwrap();
        zw.start_file("bin/tool.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"2").unwrap();
        zw.finish().unwrap();
    }
    let dup_sha = sha256_hex(&fs::read(&dup).unwrap());
    let req_dup = InstallRequest::new(InstallerKind::Msix).with_mode(InstallMode::Portable(
        PortableConfig::new(dir.path().join("d")),
    ));
    assert!(matches!(
        installer.install_local(&dup, &dup_sha, &req_dup),
        Err(Error::Zip(_))
    ));
}

#[test]
fn msix_plan_normalizes_verbatim_drive_prefix_but_rejects_wildcards() {
    let verbatim = Path::new(r"\\?\C:\Temp\app.msix");
    let plain = Path::new(r"C:\Temp\app.msix");
    for scope in [InstallScope::User, InstallScope::Machine] {
        let req = InstallRequest::new(InstallerKind::Msix).with_scope(scope);
        let verbatim_plan = plan_install(verbatim, &req).unwrap().unwrap();
        let plain_plan = plan_install(plain, &req).unwrap().unwrap();
        assert_eq!(verbatim_plan.args, plain_plan.args);
        assert!(!verbatim_plan.args[3].contains(r"\\?\"));
    }

    for bad in [
        r"\\?\C:\Temp\app?.msix",
        r"C:\Temp\app[1].msix",
        r"C:\Temp\app*.msix",
        r"\\?\UNC\server\share\app.msix",
    ] {
        let err = plan_install(Path::new(bad), &InstallRequest::new(InstallerKind::Msix));
        assert!(
            matches!(
                err,
                Err(Error::Invalid("wildcard characters in MSIX/AppX path"))
            ),
            "expected wildcard rejection for {bad}, got {err:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn portable_extraction_rejects_intermediate_symlink_destination_before_writing() {
    use std::os::unix::fs::symlink;

    let dir = test_dir();
    let real = dir.path().join("real");
    fs::create_dir_all(&real).unwrap();
    let link = dir.path().join("symlink_dir");
    symlink(&real, &link).unwrap();
    let target = link.join("nested");

    let archive = dir.path().join("payload.msix");
    {
        let f = fs::File::create(&archive).unwrap();
        let mut zw = ZipWriter::new(f);
        zw.start_file("bin/app.exe", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"MZ-APP").unwrap();
        zw.finish().unwrap();
    }
    let sha = sha256_hex(&fs::read(&archive).unwrap());
    let req = InstallRequest::new(InstallerKind::Msix)
        .with_mode(InstallMode::Portable(PortableConfig::new(&target)));
    let installer = WinInstaller::offline();
    let error = installer.install_local(&archive, &sha, &req).unwrap_err();
    assert!(
        matches!(error, Error::Zip(_)),
        "expected symlink rejection, got {error:?}"
    );
    assert!(fs::read_dir(&real).unwrap().next().is_none());
    assert!(!real.join("nested").exists());
}
