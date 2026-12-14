//! MIT client for the LGPL RPM (`librpm`) shim.
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use libloading::Library;
use neotales_ospm_core::{IsInstalled, List, Package, PackageName, QueryOptions};

type Callback = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32;
type Enumerate = unsafe extern "C" fn(*const c_char, Option<Callback>, *mut c_void) -> i32;

/// Error loading or querying the RPM shim.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// Shared library or symbol load failure.
    Load(libloading::Error),
    /// Unsupported shim ABI version.
    Version(u32),
    /// A string contained a NUL byte.
    InvalidInput,
    /// The native query or its callback failed.
    Query,
    /// An unknown provider-specific option was supplied.
    UnsupportedOption(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(e) => write!(f, "rpm shim: {e}"),
            Self::Version(v) => write!(f, "unsupported rpm shim ABI version {v}"),
            Self::InvalidInput => f.write_str("invalid native librpm path"),
            Self::Query => f.write_str("librpm package query failed"),
            Self::UnsupportedOption(key) => write!(f, "unsupported rpm option: {key}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Load(e) => Some(e),
            Self::Version(_) | Self::InvalidInput | Self::Query | Self::UnsupportedOption(_) => {
                None
            }
        }
    }
}

/// Native RPM client backed by a dynamically loaded `rpm-shim` shared library.
pub struct Rpm {
    _library: &'static Library,
    enumerate: Enumerate,
    librpm: CString,
}

impl fmt::Debug for Rpm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rpm").finish_non_exhaustive()
    }
}

impl Rpm {
    /// Loads the LGPL `rpm-shim` shared library along with a trusted `librpm` path.
    ///
    /// # Safety
    /// Both libraries must be trusted and implement their documented ABIs.
    /// Loading shared libraries can execute arbitrary initialization code.
    pub unsafe fn load(shim: impl AsRef<Path>, librpm: &str) -> Result<Self, Error> {
        let shim = shim.as_ref();
        if !shim.is_absolute() || !crate::validate_native_library_path(librpm) {
            return Err(Error::InvalidInput);
        }
        let librpm = CString::new(librpm).map_err(|_| Error::InvalidInput)?;
        let library = crate::pin_library(shim).map_err(Error::Load)?;
        // SAFETY: Caller promises the shim provides the ABI version symbol.
        let version = unsafe {
            let version_fn = *library
                .get::<unsafe extern "C" fn() -> u32>(b"neotales_ospm_rpm_abi_version\0")
                .map_err(Error::Load)?;
            version_fn()
        };
        if version != 1 {
            return Err(Error::Version(version));
        }
        // SAFETY: ABI version 1 verified above.
        let enumerate = unsafe {
            *library
                .get::<Enumerate>(b"neotales_ospm_rpm_list\0")
                .map_err(Error::Load)?
        };
        Ok(Self {
            _library: library,
            enumerate,
            librpm,
        })
    }
}

unsafe extern "C" fn collect(
    context: *mut c_void,
    name: *const c_char,
    version: *const c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if context.is_null() || name.is_null() || version.is_null() {
            return -1;
        }
        // SAFETY: Trusted shim guarantees callback pointers remain valid for the call.
        let (packages, name, version) = unsafe {
            (
                &mut *context.cast::<Vec<Package>>(),
                CStr::from_ptr(name),
                CStr::from_ptr(version),
            )
        };
        let (Ok(name), Ok(version)) = (name.to_str(), version.to_str()) else {
            return -1;
        };
        packages.push(Package {
            name: name.into(),
            version: version.into(),
            metadata: Default::default(),
        });
        0
    }))
    .unwrap_or(-1)
}

impl List for Rpm {
    type Error = Error;

    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(Error::UnsupportedOption(key.clone()));
        }
        let mut packages: Vec<Package> = Vec::new();
        // SAFETY: Shim validated at `Rpm::load`; `packages` outlives this call.
        let status = unsafe {
            (self.enumerate)(
                self.librpm.as_ptr(),
                Some(collect),
                (&mut packages as *mut Vec<Package>).cast(),
            )
        };
        if status != 0 {
            return Err(Error::Query);
        }
        let q_lower = query.trim().to_ascii_lowercase();
        packages.retain(|p| {
            (q_lower.is_empty() || p.name.to_ascii_lowercase().contains(&q_lower))
                && options.version.as_ref().is_none_or(|v| v == &p.version)
        });
        Ok(packages)
    }
}

impl IsInstalled for Rpm {
    type Error = Error;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Error> {
        Ok(self
            .list(package.as_str(), &QueryOptions::default())?
            .iter()
            .any(|p| p.name == package.as_str()))
    }
}
