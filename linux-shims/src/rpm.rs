//! LGPL C ABI shim for read-only native `librpm` database queries.
//!
//! `librpm` is dual GPL-2.0-or-later / LGPL-2.1-or-later. Isolating native
//! symbols behind this crate allows MIT clients (`neotales-ospm-rpm`) to load the
//! shim dynamically without statically linking RPM into core crates.
use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr::null;
use std::sync::Mutex;

use libloading::Library;
use neotales_ospm_core::{IsInstalled, List, Package, PackageName, QueryOptions};

static RPM_LOCK: Mutex<()> = Mutex::new(());

const RPMDBI_PACKAGES: c_uint = 0;
const RPMTAG_NAME: c_uint = 1000;
const RPMTAG_VERSION: c_uint = 1001;
const RPMTAG_RELEASE: c_uint = 1002;
const RPMTAG_ARCH: c_uint = 1022;

type RpmReadConfigFiles = unsafe extern "C" fn(*const c_char, *const c_char) -> c_int;
type RpmtsCreate = unsafe extern "C" fn() -> *mut c_void;
type RpmtsFree = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type RpmtsInitIterator =
    unsafe extern "C" fn(*const c_void, c_uint, *const c_void, usize) -> *mut c_void;
type RpmdbNextIterator = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type RpmdbFreeIterator = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type HeaderGetString = unsafe extern "C" fn(*mut c_void, c_uint) -> *const c_char;

/// Error loading or querying `librpm`.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// A shared library or required symbol could not be loaded.
    Load(libloading::Error),
    /// Reading RPM configuration files failed.
    Config(c_int),
    /// Failed to initialize an RPM transaction set or database iterator.
    Database,
    /// An unknown provider-specific option was supplied.
    UnsupportedOption(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(e) => write!(f, "librpm: {e}"),
            Self::Config(code) => write!(f, "librpm rpmReadConfigFiles failed: {code}"),
            Self::Database => f.write_str("librpm database query failed"),
            Self::UnsupportedOption(key) => write!(f, "unsupported rpm option: {key}"),
        }
    }
}

impl std::error::Error for Error {}

/// Native `librpm` client loaded dynamically via `libloading`.
pub struct Rpm {
    library: &'static Library,
}

impl fmt::Debug for Rpm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rpm").finish_non_exhaustive()
    }
}

struct TxSet {
    ptr: *mut c_void,
    free: RpmtsFree,
}

impl Drop for TxSet {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` was returned by `rpmtsCreate`.
            unsafe {
                (self.free)(self.ptr);
            }
        }
    }
}

struct DbIter {
    ptr: *mut c_void,
    free: RpmdbFreeIterator,
}

impl Drop for DbIter {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` was returned by `rpmtsInitIterator`.
            unsafe {
                (self.free)(self.ptr);
            }
        }
    }
}

impl Rpm {
    /// Loads a trusted `librpm` shared library (`librpm.so.10` or `librpm.so`).
    ///
    /// # Safety
    /// The given library must be a trusted, ABI-compatible `librpm`. Loading a shared
    /// library can execute arbitrary initialization code, and `rpmReadConfigFiles`
    /// initializes global process RPM configuration.
    pub unsafe fn load(library: impl AsRef<Path>) -> Result<Self, Error> {
        use std::sync::OnceLock;
        static CONFIG_INIT: OnceLock<Result<(), c_int>> = OnceLock::new();

        let library = crate::pin_library(library.as_ref()).map_err(Error::Load)?;
        // SAFETY: Caller vouches this library implements `rpmReadConfigFiles`.
        let read_cfg = unsafe {
            *library
                .get::<RpmReadConfigFiles>(b"rpmReadConfigFiles\0")
                .map_err(Error::Load)?
        };
        if let Err(rc) = CONFIG_INIT.get_or_init(|| {
            let _guard = RPM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: Initializes global `librpm` configuration once in the process.
            let rc = unsafe { read_cfg(null(), null()) };
            if rc == 0 { Ok(()) } else { Err(rc) }
        }) {
            return Err(Error::Config(*rc));
        }
        Ok(Self { library })
    }

    fn stream_packages<F>(&self, mut visit: F) -> Result<(), Error>
    where
        F: FnMut(&str, &str, Option<&str>) -> std::ops::ControlFlow<Result<(), Error>>,
    {
        let _guard = RPM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: Trusted `librpm` loaded in `Rpm::load`, all pointers guarded by RAII `Drop`.
        unsafe {
            let ts_create = *self
                .library
                .get::<RpmtsCreate>(b"rpmtsCreate\0")
                .map_err(Error::Load)?;
            let ts_free = *self
                .library
                .get::<RpmtsFree>(b"rpmtsFree\0")
                .map_err(Error::Load)?;
            let init_iter = *self
                .library
                .get::<RpmtsInitIterator>(b"rpmtsInitIterator\0")
                .map_err(Error::Load)?;
            let next_iter = *self
                .library
                .get::<RpmdbNextIterator>(b"rpmdbNextIterator\0")
                .map_err(Error::Load)?;
            let free_iter = *self
                .library
                .get::<RpmdbFreeIterator>(b"rpmdbFreeIterator\0")
                .map_err(Error::Load)?;
            let get_str = *self
                .library
                .get::<HeaderGetString>(b"headerGetString\0")
                .map_err(Error::Load)?;

            let ts_ptr = ts_create();
            if ts_ptr.is_null() {
                return Err(Error::Database);
            }
            let ts = TxSet {
                ptr: ts_ptr,
                free: ts_free,
            };

            let iter_ptr = init_iter(ts.ptr, RPMDBI_PACKAGES, null(), 0);
            if iter_ptr.is_null() {
                // `rpmtsInitIterator` returns NULL when opening/initializing the
                // RPM database fails (rpmts.c); an empty database still yields a
                // live iterator whose first `rpmdbNextIterator` is null.
                return Err(Error::Database);
            }
            let iter = DbIter {
                ptr: iter_ptr,
                free: free_iter,
            };

            loop {
                let hdr = next_iter(iter.ptr);
                if hdr.is_null() {
                    break;
                }
                let name_ptr = get_str(hdr, RPMTAG_NAME);
                if name_ptr.is_null() {
                    continue;
                }
                let Ok(name) = CStr::from_ptr(name_ptr).to_str() else {
                    continue;
                };
                let ver_ptr = get_str(hdr, RPMTAG_VERSION);
                let rel_ptr = get_str(hdr, RPMTAG_RELEASE);
                let ver = if ver_ptr.is_null() {
                    std::borrow::Cow::Borrowed("")
                } else {
                    CStr::from_ptr(ver_ptr).to_string_lossy()
                };
                let rel = if rel_ptr.is_null() {
                    std::borrow::Cow::Borrowed("")
                } else {
                    CStr::from_ptr(rel_ptr).to_string_lossy()
                };
                let version: std::borrow::Cow<'_, str> = if rel.is_empty() {
                    ver
                } else {
                    std::borrow::Cow::Owned(format!("{ver}-{rel}"))
                };
                let arch_ptr = get_str(hdr, RPMTAG_ARCH);
                let arch = (!arch_ptr.is_null())
                    .then(|| CStr::from_ptr(arch_ptr).to_str().ok())
                    .flatten()
                    .filter(|s| !s.is_empty());
                if let std::ops::ControlFlow::Break(res) = visit(name, &version, arch) {
                    return res;
                }
            }
            Ok(())
        }
    }
}

impl List for Rpm {
    type Error = Error;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(Error::UnsupportedOption(key.clone()));
        }
        let q_lower = query.trim().to_ascii_lowercase();
        let mut packages = Vec::new();
        self.stream_packages(|name, version, arch| {
            if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
                return std::ops::ControlFlow::Continue(());
            }
            if options.version.as_deref().is_some_and(|w| w != version) {
                return std::ops::ControlFlow::Continue(());
            }
            let mut metadata = BTreeMap::new();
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

impl IsInstalled for Rpm {
    type Error = Error;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Error> {
        let mut found = false;
        self.stream_packages(|name, _, _| {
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

/// ABI version of the RPM shim.
#[unsafe(no_mangle)]
pub extern "C" fn neotales_ospm_rpm_abi_version() -> u32 {
    1
}

/// Enumerates installed RPM packages using `librpm`.
///
/// # Safety
/// All string pointers must be valid, NUL-terminated UTF-8 strings for the call.
/// `library` must name a trusted `librpm`. The callback must not unwind and must
/// not retain the borrowed string pointers. `context` must be valid for it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neotales_ospm_rpm_list(
    library: *const c_char,
    callback: Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32>,
    context: *mut c_void,
) -> i32 {
    if library.is_null() || callback.is_none() {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees `library` is a valid NUL-terminated UTF-8 string.
        let Ok(library) = (unsafe { CStr::from_ptr(library).to_str() }) else {
            return -1;
        };
        // SAFETY: Caller guarantees `library` is a trusted `librpm`.
        let Ok(rpm) = (unsafe { Rpm::load(library) }) else {
            return -1;
        };
        let callback = callback.expect("checked above");
        let res = rpm.stream_packages(|name, version, _| {
            let (Ok(name), Ok(version)) = (CString::new(name), CString::new(version)) else {
                return std::ops::ControlFlow::Break(Err(Error::Database));
            };
            // SAFETY: Caller guarantees callback and context validity.
            let rc = unsafe { callback(context, name.as_ptr(), version.as_ptr()) };
            if rc > 0 {
                std::ops::ControlFlow::Break(Ok(()))
            } else if rc < 0 {
                std::ops::ControlFlow::Break(Err(Error::Database))
            } else {
                std::ops::ControlFlow::Continue(())
            }
        });
        if res.is_ok() { 0 } else { -1 }
    }))
    .unwrap_or(-1)
}
