//! Unit tests for `neotales-ospm-winget` COM identifiers and error classification.

#![cfg(feature = "winget-native")]
#[cfg(not(windows))]
use neotales_ospm_windows::winget::WingetNative;
use neotales_ospm_windows::winget::{
    CLSID_CREATE_COMPOSITE_PACKAGE_CATALOG_OPTIONS, CLSID_FIND_PACKAGES_OPTIONS,
    CLSID_INSTALL_OPTIONS, CLSID_PACKAGE_MANAGER, CLSID_PACKAGE_MANAGER_PREVIEW,
    CLSID_PACKAGE_MATCH_FILTER, CLSID_UNINSTALL_OPTIONS, Guid, IID_IINSPECTABLE, IID_IUNKNOWN,
    WingetComError, provider_id,
};

#[test]
fn guid_layout_and_display_match_winget_idl() {
    assert_eq!(std::mem::size_of::<Guid>(), 16);
    assert_eq!(
        CLSID_PACKAGE_MANAGER.to_string(),
        "C53A4F16-787E-42A4-B304-29EFFB4BF597"
    );
    assert_eq!(
        CLSID_PACKAGE_MANAGER_PREVIEW.to_string(),
        "74CB3139-B7C5-4B9E-9388-E6616DEA288C"
    );
    assert_eq!(
        CLSID_FIND_PACKAGES_OPTIONS.to_string(),
        "572DED96-9C60-4526-8F92-EE7D91D38C1A"
    );
    assert_eq!(
        CLSID_CREATE_COMPOSITE_PACKAGE_CATALOG_OPTIONS.to_string(),
        "526534B8-7E46-47C8-8416-B1685C327D37"
    );
    assert_eq!(
        CLSID_INSTALL_OPTIONS.to_string(),
        "1095F097-EB96-453B-B4E6-1613637F3B14"
    );
    assert_eq!(
        CLSID_UNINSTALL_OPTIONS.to_string(),
        "E1D9A11E-9F85-4D87-9C17-2B93143ADBCE"
    );
    assert_eq!(
        CLSID_PACKAGE_MATCH_FILTER.to_string(),
        "D02C9DAF-99DC-429C-B503-4E504E4AB000"
    );
    assert_eq!(
        IID_IUNKNOWN.to_string(),
        "00000000-0000-0000-C000-000000000046"
    );
    assert_eq!(
        IID_IINSPECTABLE.to_string(),
        "AF86E2E0-B12D-4C6A-9C5A-D7AA65101E90"
    );
    assert_eq!(provider_id(), "winget-com");
}

#[test]
fn hresult_classification_and_non_windows_behavior() {
    assert_eq!(
        WingetComError::from_hresult(0x8004_0154_u32 as i32),
        WingetComError::ClassNotRegistered
    );
    assert_eq!(
        WingetComError::from_hresult(0x8007_0005_u32 as i32),
        WingetComError::AccessDenied
    );
    assert_eq!(WingetComError::from_hresult(-1), WingetComError::Com(-1));

    #[cfg(not(windows))]
    assert_eq!(
        WingetNative::connect().unwrap_err(),
        WingetComError::UnsupportedPlatform
    );
}
