//! LGPL C ABI shim for read-only native `libflatpak` queries.
//!
//! `libflatpak` is LGPL-2.1-or-later and pulls in GLib/OSTree system libraries. Keeping it in a
//! separate dynamically loaded shim preserves minimal dependency weight and clean license isolation
//! for MIT clients (`neotales-ospm-flatpak`).
use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Mutex;

use libloading::Library;
use neotales_ospm_core::{IsInstalled, List, Package, PackageName, QueryOptions};

static FLATPAK_LOCK: Mutex<()> = Mutex::new(());

#[repr(C)]
struct GPtrArray {
    pdata: *mut *mut c_void,
    len: u32,
}

type InstallationNew = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type ListInstalledRefs =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> *mut GPtrArray;
type RefGetStr = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type GPtrArrayUnref = unsafe extern "C" fn(*mut GPtrArray);
type GObjectUnref = unsafe extern "C" fn(*mut c_void);
type GErrorFree = unsafe extern "C" fn(*mut c_void);

/// Installation scope for native `libflatpak` queries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FlatpakScope {
    /// System-wide Flatpak installation (`flatpak_installation_new_system`).
    #[default]
    System,
    /// Per-user Flatpak installation (`flatpak_installation_new_user`).
    User,
}

/// Error loading or querying `libflatpak`.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// Shared library or required symbol could not be loaded.
    Load(libloading::Error),
    /// Opening the Flatpak installation failed.
    OpenInstallation,
    /// Listing installed refs failed.
    Query,
    /// An unknown provider-specific option was supplied.
    UnsupportedOption(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(e) => write!(f, "libflatpak: {e}"),
            Self::OpenInstallation => f.write_str("libflatpak failed to open installation"),
            Self::Query => f.write_str("libflatpak query failed"),
            Self::UnsupportedOption(key) => write!(f, "unsupported flatpak option: {key}"),
        }
    }
}

impl std::error::Error for Error {}

struct GObj {
    ptr: *mut c_void,
    unref: GObjectUnref,
}

impl Drop for GObj {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` is a live GObject returned by `libflatpak`.
            unsafe {
                (self.unref)(self.ptr);
            }
        }
    }
}

struct PtrArrayGuard {
    ptr: *mut GPtrArray,
    unref: GPtrArrayUnref,
}

impl Drop for PtrArrayGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` is a live `GPtrArray` returned by `list_installed_refs`.
            unsafe {
                (self.unref)(self.ptr);
            }
        }
    }
}

/// Native `libflatpak` client loaded dynamically via `libloading`.
pub struct Flatpak {
    library: &'static Library,
    scope: FlatpakScope,
}

impl fmt::Debug for Flatpak {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Flatpak")
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl Flatpak {
    /// Loads a trusted `libflatpak` shared library (`libflatpak.so.0`).
    ///
    /// # Safety
    /// The given library must be a trusted, ABI-compatible `libflatpak` with GLib/GObject symbols
    /// available in its dynamic link closure. Loading a shared library executes initializers.
    pub unsafe fn load(library: impl AsRef<Path>, scope: FlatpakScope) -> Result<Self, Error> {
        let library = crate::pin_library(library.as_ref()).map_err(Error::Load)?;
        Ok(Self { library, scope })
    }

    fn stream_refs<F>(&self, mut visit: F) -> Result<(), Error>
    where
        F: FnMut(
            &str,
            &str,
            Option<&str>,
            Option<&str>,
        ) -> std::ops::ControlFlow<Result<(), Error>>,
    {
        let _guard = FLATPAK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `libflatpak` symbols resolved once per call; returned GLib handles freed via RAII.
        unsafe {
            let new_install_sym: &[u8] = match self.scope {
                FlatpakScope::System => b"flatpak_installation_new_system\0",
                FlatpakScope::User => b"flatpak_installation_new_user\0",
            };
            let new_install = *self
                .library
                .get::<InstallationNew>(new_install_sym)
                .map_err(Error::Load)?;
            let list_refs = *self
                .library
                .get::<ListInstalledRefs>(b"flatpak_installation_list_installed_refs\0")
                .map_err(Error::Load)?;
            let get_name = *self
                .library
                .get::<RefGetStr>(b"flatpak_ref_get_name\0")
                .map_err(Error::Load)?;
            let get_branch = *self
                .library
                .get::<RefGetStr>(b"flatpak_ref_get_branch\0")
                .map_err(Error::Load)?;
            let get_arch = *self
                .library
                .get::<RefGetStr>(b"flatpak_ref_get_arch\0")
                .map_err(Error::Load)?;
            let get_appdata_ver = *self
                .library
                .get::<RefGetStr>(b"flatpak_installed_ref_get_appdata_version\0")
                .map_err(Error::Load)?;
            let ptr_array_unref = *self
                .library
                .get::<GPtrArrayUnref>(b"g_ptr_array_unref\0")
                .map_err(Error::Load)?;
            let object_unref = *self
                .library
                .get::<GObjectUnref>(b"g_object_unref\0")
                .map_err(Error::Load)?;
            let error_free = self.library.get::<GErrorFree>(b"g_error_free\0").ok();

            let mut gerr: *mut c_void = null_mut();
            let inst_ptr = new_install(null_mut(), &mut gerr);
            if !gerr.is_null() {
                if let Some(free) = error_free {
                    free(gerr);
                }
                return Err(Error::OpenInstallation);
            }
            if inst_ptr.is_null() {
                return Err(Error::OpenInstallation);
            }
            let inst = GObj {
                ptr: inst_ptr,
                unref: object_unref,
            };

            let mut gerr2: *mut c_void = null_mut();
            let refs_ptr = list_refs(inst.ptr, null_mut(), &mut gerr2);
            if !gerr2.is_null() {
                if let Some(free) = error_free {
                    free(gerr2);
                }
                return Err(Error::Query);
            }
            if refs_ptr.is_null() {
                return Ok(());
            }
            let refs = PtrArrayGuard {
                ptr: refs_ptr,
                unref: ptr_array_unref,
            };

            let arr = &*refs.ptr;
            let count = arr.len as usize;
            if count > 0 && arr.pdata.is_null() {
                return Err(Error::Query);
            }
            for i in 0..count {
                let r = *arr.pdata.add(i);
                if r.is_null() {
                    continue;
                }
                let name_ptr = get_name(r);
                if name_ptr.is_null() {
                    continue;
                }
                let Ok(name) = CStr::from_ptr(name_ptr).to_str() else {
                    continue;
                };
                let ver_ptr = get_appdata_ver(r);
                let branch_ptr = get_branch(r);
                let arch_ptr = get_arch(r);
                let branch = opt_cstr_ref(branch_ptr);
                let arch = opt_cstr_ref(arch_ptr);
                let version = opt_cstr_ref(ver_ptr).or(branch).unwrap_or("");
                if let std::ops::ControlFlow::Break(res) = visit(name, version, branch, arch) {
                    return res;
                }
            }
            Ok(())
        }
    }
}

impl List for Flatpak {
    type Error = Error;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(Error::UnsupportedOption(key.clone()));
        }
        let q_lower = query.trim().to_ascii_lowercase();
        let mut packages = Vec::new();
        self.stream_refs(|name, version, branch, arch| {
            if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
                return std::ops::ControlFlow::Continue(());
            }
            if options.version.as_deref().is_some_and(|w| w != version) {
                return std::ops::ControlFlow::Continue(());
            }
            let mut metadata = BTreeMap::new();
            if let Some(b) = branch {
                metadata.insert("branch".to_owned(), b.to_owned());
            }
            if let Some(a) = arch {
                metadata.insert("architecture".to_owned(), a.to_owned());
            }
            packages.push(Package {
                name: name.to_owned(),
                version: version.to_owned(),
                metadata,
            });
            std::ops::ControlFlow::Continue(())
        })?;
        Ok(packages)
    }
}

unsafe fn opt_cstr_ref<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Caller verified non-null NUL-terminated C string.
    let s = unsafe { CStr::from_ptr(ptr) }.to_str().ok()?.trim();
    (!s.is_empty()).then_some(s)
}

impl IsInstalled for Flatpak {
    type Error = Error;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Error> {
        let mut found = false;
        self.stream_refs(|name, _, _, _| {
            if name == package.as_str() {
                found = true;
                std::ops::ControlFlow::Break(Ok(()))
            } else {
                std::ops::ControlFlow::Continue(())
            }
        })?;
        Ok(found)
    }
}

/// ABI version of the Flatpak shim.
#[unsafe(no_mangle)]
pub extern "C" fn neotales_ospm_flatpak_abi_version() -> u32 {
    1
}

/// Enumerates installed Flatpak refs using `libflatpak` (`user_scope != 0` queries user scope).
///
/// # Safety
/// `library` must be a valid NUL-terminated UTF-8 string naming a trusted `libflatpak`.
/// The callback must not unwind or retain borrowed string pointers. `context` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neotales_ospm_flatpak_list(
    library: *const c_char,
    user_scope: c_int,
    callback: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32>,
    context: *mut c_void,
) -> i32 {
    if library.is_null() || callback.is_none() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees valid string pointer.
        let Ok(library) = (unsafe { CStr::from_ptr(library).to_str() }) else {
            return -1;
        };
        let scope = if user_scope != 0 {
            FlatpakScope::User
        } else {
            FlatpakScope::System
        };
        // SAFETY: Caller vouches for trusted library.
        let Ok(fp) = (unsafe { Flatpak::load(library, scope) }) else {
            return -1;
        };
        let callback = callback.expect("checked above");
        let res = fp.stream_refs(|name, version, _, _| {
            let (Ok(name), Ok(version)) = (CString::new(name), CString::new(version)) else {
                return std::ops::ControlFlow::Break(Err(Error::Query));
            };
            // SAFETY: Caller guarantees callback and context validity.
            let rc = unsafe { callback(context, name.as_ptr(), version.as_ptr()) };
            if rc > 0 {
                std::ops::ControlFlow::Break(Ok(()))
            } else if rc < 0 {
                std::ops::ControlFlow::Break(Err(Error::Query))
            } else {
                std::ops::ControlFlow::Continue(())
            }
        });
        if res.is_ok() { 0 } else { -1 }
    }))
    .unwrap_or(-1)
}
