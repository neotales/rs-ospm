//! Independent capabilities for operating system package managers.
//!
//! A backend implements only the operations it supports. The portable interface
//! does not elevate privileges or assume that package names are interchangeable
//! across managers.
#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::Path;

/// A package and version in the target manager's namespace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Package {
    /// Manager-specific package name, including any architecture qualifier.
    pub name: String,
    /// Version as reported by the manager, without cross-manager comparison.
    pub version: String,
    /// Optional manager-specific fields. Keys and values are backend-defined.
    pub metadata: BTreeMap<String, String>,
}

/// Options for listing or searching packages.
#[derive(Default)]
pub struct QueryOptions {
    /// Match this exact manager-specific version when present.
    pub version: Option<String>,
    /// Extra literal CLI flags or arguments passed through by CLI backends (never shell-evaluated).
    pub flags: Vec<String>,
    /// Provider-specific, thread-safe values. Drivers downcast supported keys
    /// to their documented types.
    ///
    /// Providers document supported keys and should reject unknown keys rather
    /// than silently ignore them.
    pub extra: BTreeMap<String, Box<dyn std::any::Any + Send + Sync>>,
}

impl QueryOptions {
    /// Creates default query options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the exact manager-specific version filter.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// Appends an extra literal CLI flag or argument.
    pub fn with_flag(mut self, flag: impl Into<String>) -> Self {
        self.flags.push(flag.into());
        self
    }

    /// Appends multiple extra literal CLI flags or arguments.
    pub fn with_flags<I, S>(mut self, flags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.flags.extend(flags.into_iter().map(Into::into));
        self
    }

    /// Inserts a provider-specific option into [`QueryOptions::extra`].
    pub fn with_extra(
        mut self,
        key: impl Into<String>,
        value: Box<dyn std::any::Any + Send + Sync>,
    ) -> Self {
        self.extra.insert(key.into(), value);
        self
    }
}

impl fmt::Debug for QueryOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryOptions")
            .field("version", &self.version)
            .field("flags", &self.flags)
            .field("extra_keys", &self.extra.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Options for package mutations such as install, remove, update, or pin.
#[derive(Default)]
pub struct ActionOptions {
    /// Optional manager-specific version to target.
    pub version: Option<String>,
    /// Extra literal CLI flags or arguments appended by CLI backends (never shell-evaluated).
    pub flags: Vec<String>,
    /// Provider-specific, thread-safe values. Drivers downcast supported keys
    /// to their documented types.
    pub extra: BTreeMap<String, Box<dyn std::any::Any + Send + Sync>>,
}

impl ActionOptions {
    /// Creates default action options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the manager-specific version to target.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// Appends an extra literal CLI flag or argument.
    pub fn with_flag(mut self, flag: impl Into<String>) -> Self {
        self.flags.push(flag.into());
        self
    }

    /// Appends multiple extra literal CLI flags or arguments.
    pub fn with_flags<I, S>(mut self, flags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.flags.extend(flags.into_iter().map(Into::into));
        self
    }

    /// Inserts a provider-specific option into [`ActionOptions::extra`].
    pub fn with_extra(
        mut self,
        key: impl Into<String>,
        value: Box<dyn std::any::Any + Send + Sync>,
    ) -> Self {
        self.extra.insert(key.into(), value);
        self
    }
}

impl fmt::Debug for ActionOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionOptions")
            .field("version", &self.version)
            .field("flags", &self.flags)
            .field("extra_keys", &self.extra.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// A package source in the target manager's namespace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    /// Manager-specific identifier used to select the source.
    pub id: String,
    /// Manager-specific source definition or location.
    pub location: String,
    /// Optional manager-specific fields.
    pub metadata: BTreeMap<String, String>,
}

/// A package identifier in the target manager's own namespace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageName(String);

impl PackageName {
    /// Validates a conservative, portable package identifier.
    ///
    /// Manager-specific syntax that cannot be represented here can be used
    /// through the backend's native API instead.
    pub fn new(name: impl Into<String>) -> Result<Self, InvalidPackageName> {
        let name = name.into();
        if name.is_empty()
            || name.len() > 256
            || name == "."
            || name == ".."
            || name.starts_with('-')
            || name.starts_with(':')
            || name.ends_with(':')
            || name.matches(':').count() > 1
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".+-_:".contains(&c))
        {
            return Err(InvalidPackageName);
        }
        Ok(Self(name))
    }

    /// Returns the identifier as provided by the caller.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An identifier cannot be used by the portable API.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidPackageName;

impl fmt::Display for InvalidPackageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid package name")
    }
}

impl Error for InvalidPackageName {}

/// Installs a package using its manager-specific name.
pub trait Install {
    /// Backend-specific error, including native API errors when applicable.
    type Error: Error + Send + Sync + 'static;

    /// Install a package with explicit options; privilege and interaction policy belong to the caller.
    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;

    /// Install a package; privilege and interaction policy belong to the caller.
    fn install(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.install_with_options(package, &ActionOptions::default())
    }
}

/// Removes a package using its manager-specific name.
pub trait Remove {
    /// Backend-specific error, including native API errors when applicable.
    type Error: Error + Send + Sync + 'static;

    /// Remove a package with explicit options.
    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;

    /// Remove a package without promising removal of configuration or dependencies.
    fn remove(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.remove_with_options(package, &ActionOptions::default())
    }
}

/// Checks whether a package is installed.
pub trait IsInstalled {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;

    /// Checks the manager's package database.
    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error>;
}

/// Upgrades one installed package to the manager's selected version.
pub trait Update {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Upgrade the specified package with explicit options, without updating source metadata.
    fn update_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;

    /// Upgrade the specified package, without updating source metadata.
    fn update(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.update_with_options(package, &ActionOptions::default())
    }
}

/// Lists installed packages.
pub trait List {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Return installed packages with the installed version. Query syntax is
    /// backend-specific; an empty query requests all installed packages.
    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error>;

    /// Return all installed packages using the backend's default options.
    fn list_all(&self) -> Result<Vec<Package>, Self::Error> {
        self.list("", &QueryOptions::default())
    }
}

/// Searches available packages.
pub trait Search {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Search using the backend's query syntax. Versions are manager-selected
    /// or explicitly documented by the backend.
    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error>;
}

/// Optional source management capability.
pub trait Sources {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// List configured sources.
    fn list_sources(&self) -> Result<Vec<Source>, Self::Error>;
    /// Add the manager-specific source definition.
    fn add_source(&self, source: &Source) -> Result<(), Self::Error>;
    /// Remove a source selected by its manager-specific identifier.
    fn remove_source(&self, id: &str) -> Result<(), Self::Error>;
}

/// Optional capability to refresh source metadata, distinct from package upgrades.
pub trait UpdateSources {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Refresh configured sources with explicit options.
    fn update_sources_with_options(&self, options: &ActionOptions) -> Result<(), Self::Error>;

    /// Refresh configured sources.
    fn update_sources(&self) -> Result<(), Self::Error> {
        self.update_sources_with_options(&ActionOptions::default())
    }
}

/// Optional capability to prevent or resume automatic package upgrades.
pub trait Pin {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Hold the installed package at its current version with explicit options.
    fn pin_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;
    /// Remove the hold with explicit options.
    fn unpin_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;

    /// Hold the installed package at its current version.
    fn pin(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.pin_with_options(package, &ActionOptions::default())
    }
    /// Remove the hold.
    fn unpin(&self, package: &PackageName) -> Result<(), Self::Error> {
        self.unpin_with_options(package, &ActionOptions::default())
    }
}

/// Optional capability to install a local package file.
pub trait InstallFile {
    /// Backend-specific error.
    type Error: Error + Send + Sync + 'static;
    /// Install the package file with explicit options, leaving dependency handling to the manager.
    fn install_file_with_options(
        &self,
        path: &Path,
        options: &ActionOptions,
    ) -> Result<(), Self::Error>;

    /// Install the package file, leaving dependency handling to the manager.
    fn install_file(&self, path: &Path) -> Result<(), Self::Error> {
        self.install_file_with_options(path, &ActionOptions::default())
    }
}

#[cfg(test)]
mod tests {
    use super::PackageName;

    #[test]
    fn package_name_validation_rejects_traversal_oversized_and_bad_colons() {
        for valid in ["curl", "libc6:amd64", "g++", "python3.12", "foo_bar+1"] {
            assert!(PackageName::new(valid).is_ok(), "{valid:?}");
        }
        assert!(PackageName::new("a".repeat(256)).is_ok());
        assert!(PackageName::new("a".repeat(257)).is_err());

        for invalid in [
            "", ".", "..", "-flag", ":amd64", "libc6:", "foo::bar", "a:b:c", "foo bar", "foo/bar",
        ] {
            assert!(PackageName::new(invalid).is_err(), "{invalid:?}");
        }
    }
}
