//! Lightweight MIT COM/WinRT FFI client for Windows Package Manager (`Microsoft.Management.Deployment`).
//!
//! Avoids pulling in the full `windows` metadata crate so downstream binaries remain small. On
//! non-Windows targets, connection attempts return [`WingetComError::UnsupportedPlatform`].
use std::error::Error;
use std::fmt;

/// Win32 / COM `GUID` in standard mixed-endian ABI layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Guid {
    /// First 32-bit little-endian component.
    pub data1: u32,
    /// Second 16-bit little-endian component.
    pub data2: u16,
    /// Third 16-bit little-endian component.
    pub data3: u16,
    /// Final 8 big-endian bytes.
    pub data4: [u8; 8],
}

impl Guid {
    /// Constructs a [`Guid`] from a big-endian 128-bit literal (`0xAAAABBBB_CCCC_DDDD_...`).
    pub const fn from_u128(value: u128) -> Self {
        Self {
            data1: (value >> 96) as u32,
            data2: ((value >> 80) & 0xFFFF) as u16,
            data3: ((value >> 64) & 0xFFFF) as u16,
            data4: (value as u64).to_be_bytes(),
        }
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            self.data1,
            self.data2,
            self.data3,
            self.data4[0],
            self.data4[1],
            self.data4[2],
            self.data4[3],
            self.data4[4],
            self.data4[5],
            self.data4[6],
            self.data4[7],
        )
    }
}

/// Production out-of-proc CLSID for `Microsoft.Management.Deployment.PackageManager`.
pub const CLSID_PACKAGE_MANAGER: Guid = Guid::from_u128(0xC53A4F16_787E_42A4_B304_29EFFB4BF597);
/// Preview CLSID for `Microsoft.Management.Deployment.PackageManager`.
pub const CLSID_PACKAGE_MANAGER_PREVIEW: Guid =
    Guid::from_u128(0x74CB3139_B7C5_4B9E_9388_E6616DEA288C);
/// Production CLSID for `Microsoft.Management.Deployment.FindPackagesOptions`.
pub const CLSID_FIND_PACKAGES_OPTIONS: Guid =
    Guid::from_u128(0x572DED96_9C60_4526_8F92_EE7D91D38C1A);
/// Production CLSID for `Microsoft.Management.Deployment.CreateCompositePackageCatalogOptions`.
pub const CLSID_CREATE_COMPOSITE_PACKAGE_CATALOG_OPTIONS: Guid =
    Guid::from_u128(0x526534B8_7E46_47C8_8416_B1685C327D37);
/// Production CLSID for `Microsoft.Management.Deployment.InstallOptions`.
pub const CLSID_INSTALL_OPTIONS: Guid = Guid::from_u128(0x1095F097_EB96_453B_B4E6_1613637F3B14);
/// Production CLSID for `Microsoft.Management.Deployment.UninstallOptions`.
///
/// Matches Microsoft `ComClsids.h:8-13`:
/// `E1D9A11E-9F85-4D87-9C17-2B93143ADB8D`.
pub const CLSID_UNINSTALL_OPTIONS: Guid = Guid::from_u128(0xE1D9A11E_9F85_4D87_9C17_2B93143ADB8D);
/// Production CLSID for `Microsoft.Management.Deployment.PackageMatchFilter`.
pub const CLSID_PACKAGE_MATCH_FILTER: Guid =
    Guid::from_u128(0xD02C9DAF_99DC_429C_B503_4E504E4AB000);
/// Standard COM `IUnknown` interface ID.
pub const IID_IUNKNOWN: Guid = Guid::from_u128(0x00000000_0000_0000_C000_000000000046);
/// Standard WinRT `IInspectable` interface ID.
pub const IID_IINSPECTABLE: Guid = Guid::from_u128(0xAF86E2E0_B12D_4C6A_9C5A_D7AA65101E90);

/// Error returned while initializing or calling WinGet's COM/WinRT API.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WingetComError {
    /// Current host target is not Windows.
    UnsupportedPlatform,
    /// Loading `ole32.dll`, `combase.dll`, or a COM symbol failed.
    Load(String),
    /// App Installer / `WindowsPackageManagerServer.exe` CLSID is not registered (`REGDB_E_CLASSNOTREG`).
    ClassNotRegistered,
    /// Caller lacks activation permission or package identity (`E_ACCESSDENIED`).
    AccessDenied,
    /// Raw COM `HRESULT` failure code.
    Com(i32),
    /// WinRT string or array output could not be decoded as UTF-16.
    InvalidOutput,
}

impl WingetComError {
    /// Classifies a signed COM `HRESULT` (`0x80040154`, `0x80070005`, etc.).
    pub fn from_hresult(hr: i32) -> Self {
        const REGDB_E_CLASSNOTREG: i32 = 0x8004_0154_u32 as i32;
        const E_ACCESSDENIED: i32 = 0x8007_0005_u32 as i32;
        match hr {
            REGDB_E_CLASSNOTREG => Self::ClassNotRegistered,
            E_ACCESSDENIED => Self::AccessDenied,
            other => Self::Com(other),
        }
    }
}

impl fmt::Display for WingetComError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => {
                f.write_str("winget COM API is only supported on Windows hosts")
            }
            Self::Load(msg) => write!(f, "winget COM library load failed: {msg}"),
            Self::ClassNotRegistered => f.write_str(
                "winget COM server is not registered (install or repair App Installer / Microsoft.DesktopAppInstaller)",
            ),
            Self::AccessDenied => f.write_str(
                "winget COM activation denied (check package identity or DCOM permissions)",
            ),
            Self::Com(hr) => write!(f, "winget COM call failed with HRESULT 0x{:08X}", *hr as u32),
            Self::InvalidOutput => f.write_str("winget COM returned invalid UTF-16 output"),
        }
    }
}

impl Error for WingetComError {}

/// Keep `neotales-ospm-core` linked cleanly for shared downstream version types.
pub fn provider_id() -> &'static str {
    let _ = neotales_ospm_core::QueryOptions::default();
    "winget-com"
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use libloading::Library;
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WinLibrary};

    use super::{Guid, IID_IINSPECTABLE, WingetComError};

    const COINIT_MULTITHREADED: u32 = 0x0;
    const CLSCTX_LOCAL_SERVER: u32 = 0x4;
    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

    type CoInitializeExFn = unsafe extern "system" fn(*const c_void, u32) -> i32;
    type CoUninitializeFn = unsafe extern "system" fn();
    type CoCreateInstanceFn = unsafe extern "system" fn(
        *const Guid,
        *mut c_void,
        u32,
        *const Guid,
        *mut *mut c_void,
    ) -> i32;
    type CoTaskMemFreeFn = unsafe extern "system" fn(*mut c_void);
    type WindowsGetStringRawBufferFn =
        unsafe extern "system" fn(*mut c_void, *mut u32) -> *const u16;
    type WindowsDeleteStringFn = unsafe extern "system" fn(*mut c_void) -> i32;

    struct CoInitGuard {
        uninit: CoUninitializeFn,
        active: bool,
    }

    impl CoInitGuard {
        fn disarm(&mut self) -> bool {
            std::mem::replace(&mut self.active, false)
        }
    }

    impl Drop for CoInitGuard {
        fn drop(&mut self) {
            if self.active {
                // SAFETY: Balancing successful `CoInitializeEx` on this thread.
                unsafe { (self.uninit)() };
            }
        }
    }

    struct HStringGuard {
        handle: *mut c_void,
        delete: WindowsDeleteStringFn,
    }

    impl Drop for HStringGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: Valid `HSTRING` allocated by `IInspectable::GetRuntimeClassName`.
                unsafe {
                    let _ = (self.delete)(self.handle);
                }
            }
        }
    }

    struct CoTaskMemGuard<'a> {
        ptr: *mut c_void,
        ole32: &'a Library,
    }

    impl Drop for CoTaskMemGuard<'_> {
        fn drop(&mut self) {
            if !self.ptr.is_null()
                && let Ok(free) = unsafe { self.ole32.get::<CoTaskMemFreeFn>(b"CoTaskMemFree\0") }
            {
                // SAFETY: Pointer allocated by `CoTaskMemAlloc` from `GetIids`.
                unsafe { free(self.ptr) };
            }
        }
    }

    fn load_system_dll(name: &str) -> Result<Library, WingetComError> {
        // SAFETY: Restricts DLL search strictly to `%SystemRoot%\System32`.
        unsafe { WinLibrary::load_with_flags(name, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map(Library::from)
            .map_err(|e| WingetComError::Load(e.to_string()))
    }

    #[repr(C)]
    struct InspectableVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_iids: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut Guid) -> i32,
        get_runtime_class_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
        get_trust_level: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32,
    }

    /// Connected handle to `Microsoft.Management.Deployment.PackageManager` over out-of-proc COM.
    pub struct WingetNative {
        clsid: Guid,
        inspectable: *mut c_void,
        ole32: Library,
        combase: Library,
        should_uninit: bool,
    }

    impl std::fmt::Debug for WingetNative {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("WingetNative")
                .field("clsid", &self.clsid.to_string())
                .finish_non_exhaustive()
        }
    }

    impl WingetNative {
        /// Connects to the production WinGet COM server.
        pub fn connect() -> Result<Self, WingetComError> {
            Self::connect_with_clsid(super::CLSID_PACKAGE_MANAGER)
        }

        /// Connects to the preview WinGet COM server.
        pub fn connect_preview() -> Result<Self, WingetComError> {
            Self::connect_with_clsid(super::CLSID_PACKAGE_MANAGER_PREVIEW)
        }

        /// Connects to an explicit WinGet `PackageManager` COM CLSID via `CoCreateInstance`.
        ///
        /// # Safety boundary
        ///
        /// `clsid` selects which registered out-of-process COM server is
        /// activated with `CLSCTX_LOCAL_SERVER` under the caller's token. This
        /// method performs no allowlist check, so a caller must pass only
        /// trusted Microsoft WinGet CLSIDs (such as [`super::CLSID_PACKAGE_MANAGER`] or
        /// [`super::CLSID_PACKAGE_MANAGER_PREVIEW`]); an arbitrary CLSID activates the
        /// server registered for it.
        pub fn connect_with_clsid(clsid: Guid) -> Result<Self, WingetComError> {
            let ole32 = load_system_dll("ole32.dll")?;
            let combase = load_system_dll("combase.dll")?;

            // SAFETY: Standard Win32 COM entry points in `ole32.dll`.
            let (co_init, co_uninit, co_create) = unsafe {
                (
                    *ole32
                        .get::<CoInitializeExFn>(b"CoInitializeEx\0")
                        .map_err(|e| WingetComError::Load(e.to_string()))?,
                    *ole32
                        .get::<CoUninitializeFn>(b"CoUninitialize\0")
                        .map_err(|e| WingetComError::Load(e.to_string()))?,
                    *ole32
                        .get::<CoCreateInstanceFn>(b"CoCreateInstance\0")
                        .map_err(|e| WingetComError::Load(e.to_string()))?,
                )
            };

            // SAFETY: Initializing COM on the current thread before calling `CoCreateInstance`.
            let init_hr = unsafe { co_init(null(), COINIT_MULTITHREADED) };
            let should_uninit = match init_hr {
                S_OK | S_FALSE => true,
                RPC_E_CHANGED_MODE => false,
                err => return Err(WingetComError::from_hresult(err)),
            };
            let mut co_guard = CoInitGuard {
                uninit: co_uninit,
                active: should_uninit,
            };

            let mut obj: *mut c_void = null_mut();
            // SAFETY: Calling `CoCreateInstance` with valid GUID pointers and out-pointer.
            let hr = unsafe {
                co_create(
                    &clsid,
                    null_mut(),
                    CLSCTX_LOCAL_SERVER,
                    &IID_IINSPECTABLE,
                    &mut obj,
                )
            };
            if hr < 0 || obj.is_null() {
                return Err(WingetComError::from_hresult(hr));
            }
            let should_uninit = co_guard.disarm();

            Ok(Self {
                clsid,
                inspectable: obj,
                ole32,
                combase,
                should_uninit,
            })
        }

        /// Activated CLSID.
        pub fn clsid(&self) -> Guid {
            self.clsid
        }

        /// Queries the WinRT runtime class name (`IInspectable::GetRuntimeClassName`).
        pub fn runtime_class_name(&self) -> Result<String, WingetComError> {
            // SAFETY: `self.inspectable` is a live `IInspectable` COM pointer for `&self`.
            unsafe {
                let raw_buf = *self
                    .combase
                    .get::<WindowsGetStringRawBufferFn>(b"WindowsGetStringRawBuffer\0")
                    .map_err(|e| WingetComError::Load(e.to_string()))?;
                let del_str = *self
                    .combase
                    .get::<WindowsDeleteStringFn>(b"WindowsDeleteString\0")
                    .map_err(|e| WingetComError::Load(e.to_string()))?;
                let vtbl = &*(*(self.inspectable.cast::<*const InspectableVtbl>()));
                let mut hstring: *mut c_void = null_mut();
                let hr = (vtbl.get_runtime_class_name)(self.inspectable, &mut hstring);
                if hr < 0 {
                    return Err(WingetComError::from_hresult(hr));
                }
                if hstring.is_null() {
                    return Ok(String::new());
                }
                let _guard = HStringGuard {
                    handle: hstring,
                    delete: del_str,
                };
                let mut len: u32 = 0;
                let ptr = raw_buf(hstring, &mut len);
                let slice_len = usize::try_from(len).map_err(|_| WingetComError::InvalidOutput)?;
                let slice = if ptr.is_null() || slice_len == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(ptr, slice_len)
                };
                String::from_utf16(slice).map_err(|_| WingetComError::InvalidOutput)
            }
        }

        /// Queries the WinRT implemented interface IIDs (`IInspectable::GetIids`).
        pub fn interface_ids(&self) -> Result<Vec<Guid>, WingetComError> {
            // SAFETY: `self.inspectable` is a live `IInspectable` COM pointer for `&self`.
            unsafe {
                let vtbl = &*(*(self.inspectable.cast::<*const InspectableVtbl>()));
                let mut count: u32 = 0;
                let mut ptr: *mut Guid = null_mut();
                let hr = (vtbl.get_iids)(self.inspectable, &mut count, &mut ptr);
                if hr < 0 {
                    return Err(WingetComError::from_hresult(hr));
                }
                let _guard = CoTaskMemGuard {
                    ptr: ptr.cast(),
                    ole32: &self.ole32,
                };
                let slice_len =
                    usize::try_from(count).map_err(|_| WingetComError::InvalidOutput)?;
                let out = if ptr.is_null() || slice_len == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(ptr, slice_len).to_vec()
                };
                Ok(out)
            }
        }
    }

    impl Drop for WingetNative {
        fn drop(&mut self) {
            if !self.inspectable.is_null() {
                // SAFETY: Releasing the COM reference held by this wrapper.
                unsafe {
                    let vtbl = &*(*(self.inspectable.cast::<*const InspectableVtbl>()));
                    let _ = (vtbl.release)(self.inspectable);
                }
                self.inspectable = null_mut();
            }
            if self.should_uninit
                && let Ok(uninit) =
                    unsafe { self.ole32.get::<CoUninitializeFn>(b"CoUninitialize\0") }
            {
                // SAFETY: Balancing successful `CoInitializeEx`.
                unsafe { uninit() };
            }
        }
    }
}

#[cfg(not(windows))]
mod non_win {
    use super::{Guid, WingetComError};

    /// Stub native handle on non-Windows targets; [`WingetNative::connect`] returns
    /// [`WingetComError::UnsupportedPlatform`].
    #[derive(Debug)]
    pub struct WingetNative(std::marker::PhantomData<*const ()>);

    impl WingetNative {
        /// Connects to the production WinGet COM server (Windows-only).
        pub fn connect() -> Result<Self, WingetComError> {
            Err(WingetComError::UnsupportedPlatform)
        }

        /// Connects to the preview WinGet COM server (Windows-only).
        pub fn connect_preview() -> Result<Self, WingetComError> {
            Err(WingetComError::UnsupportedPlatform)
        }

        /// Connects to an explicit WinGet COM CLSID (Windows-only).
        ///
        /// On non-Windows targets this always returns
        /// [`WingetComError::UnsupportedPlatform`]; see the Windows
        /// implementation for the CLSID trust-boundary contract.
        pub fn connect_with_clsid(_clsid: Guid) -> Result<Self, WingetComError> {
            Err(WingetComError::UnsupportedPlatform)
        }

        /// Activated CLSID.
        pub fn clsid(&self) -> Guid {
            super::CLSID_PACKAGE_MANAGER
        }

        /// Queries the WinRT runtime class name (`IInspectable::GetRuntimeClassName`).
        pub fn runtime_class_name(&self) -> Result<String, WingetComError> {
            Err(WingetComError::UnsupportedPlatform)
        }

        /// Queries the WinRT implemented interface IIDs (`IInspectable::GetIids`).
        pub fn interface_ids(&self) -> Result<Vec<Guid>, WingetComError> {
            Err(WingetComError::UnsupportedPlatform)
        }
    }
}

#[cfg(not(windows))]
pub use non_win::WingetNative;
#[cfg(windows)]
pub use win::WingetNative;
