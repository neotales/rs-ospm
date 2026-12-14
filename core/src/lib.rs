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
use std::net::IpAddr;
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
///
/// This struct is non-exhaustive: construct values with [`QueryOptions::new`]
/// and its builder methods so new fields can be added without breaking callers.
#[non_exhaustive]
#[derive(Default)]
pub struct QueryOptions {
    /// Match this exact manager-specific version when present.
    pub version: Option<String>,
    /// Extra literal CLI flags or arguments passed through by CLI backends (never shell-evaluated).
    pub flags: Vec<String>,
    /// Provider-specific, thread-safe values. Drivers downcast supported keys
    /// to their documented types.
    ///
    /// Supported keys are documented by each backend and vary by operation.
    /// Backends reject unknown keys with their unsupported-option error rather
    /// than silently ignoring them; a key valid for one provider or operation
    /// may be rejected by another.
    ///
    /// Keys implemented in this workspace are:
    ///
    /// - `limit` (`u32`): `npm` search accepts `1..=250`; `cargo` search
    ///   accepts `1..=100`.
    /// - `take` (`u32`): `dotnet` tool search accepts `1..=100`.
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
///
/// This struct is non-exhaustive: construct values with [`ActionOptions::new`]
/// and its builder methods so new fields can be added without breaking callers.
#[non_exhaustive]
#[derive(Default)]
pub struct ActionOptions {
    /// Optional manager-specific version to target.
    pub version: Option<String>,
    /// Extra literal CLI flags or arguments appended by CLI backends (never shell-evaluated).
    pub flags: Vec<String>,
    /// Provider-specific, thread-safe values. Drivers downcast supported keys
    /// to their documented types.
    ///
    /// Supported keys are documented by each backend and vary by operation.
    /// Backends reject unknown keys with their unsupported-option error rather
    /// than silently ignoring them; a key valid for one provider or operation
    /// may be rejected by another.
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

/// Maximum number of bytes emitted by [`sanitize_stderr`].
pub const MAX_ERROR_STDERR_BYTES: usize = 64 * 1024;

const TRUNCATION_MARKER: &str = "\n...[truncated]";

/// Sanitizes backend stderr before attaching it to an error or log record.
///
/// Embedded URL userinfo credentials (`scheme://user:pass@host`) are replaced
/// with `scheme://[REDACTED]@host` for any URL scheme, and the result is capped
/// at [`MAX_ERROR_STDERR_BYTES`] on a UTF-8 character boundary with a
/// truncation marker appended when content is dropped.
pub fn sanitize_stderr(raw: &str) -> String {
    let redacted = redact_url_credentials(raw);
    if redacted.len() <= MAX_ERROR_STDERR_BYTES {
        return redacted;
    }
    let mut end = MAX_ERROR_STDERR_BYTES - TRUNCATION_MARKER.len();
    while end > 0 && !redacted.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + TRUNCATION_MARKER.len());
    out.push_str(&redacted[..end]);
    out.push_str(TRUNCATION_MARKER);
    out
}

fn redact_url_credentials(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let authority_start = scheme_pos + 3;
        out.push_str(&rest[..authority_start]);
        rest = &rest[authority_start..];
        let authority_end = rest
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '"' | '\'' | '<' | '>')
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            out.push_str("[REDACTED]@");
            out.push_str(&authority[at_pos + 1..]);
        } else {
            out.push_str(authority);
        }
        rest = &rest[authority_end..];
    }
    out.push_str(rest);
    out
}

/// Returns `true` when `ip` lies in a non-global IANA special-purpose range.
///
/// Covers IPv4 unspecified, private, CGNAT, loopback, link-local, IETF
/// protocol assignments, TEST-NETs, 6to4 relay, benchmarking, multicast,
/// reserved, and broadcast ranges, plus IPv6 unspecified, loopback,
/// IPv4-mapped (recursively checked), deprecated IPv4-compatible, NAT64,
/// discard, Teredo, benchmarking, documentation, 6to4, unique-local,
/// link-local, and multicast ranges.
pub fn is_non_global_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_non_global_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_global_ipv4(mapped);
            }
            let segs = v6.segments();
            if v6.is_unspecified() || v6.is_loopback() {
                return true;
            }
            // ::/96 deprecated IPv4-compatible addresses.
            if segs[..6] == [0; 6] {
                return true;
            }
            // 64:ff9b::/96 well-known NAT64 prefix.
            if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0; 4] {
                return true;
            }
            // 64:ff9b:1::/48 local-use NAT64 prefix.
            if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001 {
                return true;
            }
            // 100::/64 discard-only.
            if segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 {
                return true;
            }
            // 2001::/32 Teredo.
            if segs[0] == 0x2001 && segs[1] == 0x0000 {
                return true;
            }
            // 2001:2::/48 benchmarking.
            if segs[0] == 0x2001 && segs[1] == 0x0002 && segs[2] == 0x0000 {
                return true;
            }
            // 2001:db8::/32 documentation.
            if segs[0] == 0x2001 && segs[1] == 0x0db8 {
                return true;
            }
            // 2002::/16 6to4.
            if segs[0] == 0x2002 {
                return true;
            }
            // fc00::/7 unique local.
            if (segs[0] & 0xfe00) == 0xfc00 {
                return true;
            }
            // fe80::/10 link-local.
            if (segs[0] & 0xffc0) == 0xfe80 {
                return true;
            }
            // ff00::/8 multicast.
            (segs[0] & 0xff00) == 0xff00
        }
    }
}

fn is_non_global_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    o[0] == 0 // 0.0.0.0/8
        || o[0] == 10 // 10.0.0.0/8
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64) // 100.64.0.0/10
        || o[0] == 127 // 127.0.0.0/8
        || (o[0] == 169 && o[1] == 254) // 169.254.0.0/16
        || (o[0] == 172 && (o[1] & 0xf0) == 16) // 172.16.0.0/12
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 2) // 192.0.2.0/24
        || (o[0] == 192 && o[1] == 88 && o[2] == 99) // 192.88.99.0/24
        || (o[0] == 192 && o[1] == 168) // 192.168.0.0/16
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18.0.0/15
        || (o[0] == 198 && o[1] == 51 && o[2] == 100) // 198.51.100.0/24
        || (o[0] == 203 && o[1] == 0 && o[2] == 113) // 203.0.113.0/24
        || (o[0] & 0xf0) == 224 // 224.0.0.0/4
        || (o[0] & 0xf0) == 240 // 240.0.0.0/4, includes 255.255.255.255
}

/// Returns `true` when `host` names localhost, including trailing-dot forms
/// such as `localhost.`, `LOCALHOST..`, and `sub.localhost.`.
///
/// Optional IPv6 literal brackets are stripped before comparison; ASCII
/// lowercasing is applied.
pub fn is_localhost_hostname(host: &str) -> bool {
    let trimmed = host.trim_end_matches('.');
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed);
    let lower = bare.to_ascii_lowercase();
    lower == "localhost" || lower.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_ERROR_STDERR_BYTES, PackageName, is_localhost_hostname, is_non_global_ip,
        sanitize_stderr,
    };
    use std::net::IpAddr;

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

    #[test]
    fn sanitize_stderr_redacts_url_credentials_across_schemes() {
        let raw = "fetch https://user:secret@dl-cdn.example.org/a failed; \
                   retry http://admin@mirror.example.org:8080/b \
                   via socks5h://alice:pw@10.0.0.5:1080 and \
                   ssh://root:toor@[2001:db8::1]:22/repo \
                   git://user:@git.example.org/repo \
                   ftp://user:pass@ftp.example.org/file \
                   plain https://public.example.org/path unchanged";
        let sanitized = sanitize_stderr(raw);
        for secret in ["secret", "admin@", "alice", "pw", "root", "toor", "user:"] {
            assert!(
                !sanitized.contains(secret),
                "leaked {secret:?}: {sanitized}"
            );
        }
        assert!(sanitized.contains("https://[REDACTED]@dl-cdn.example.org/a"));
        assert!(sanitized.contains("http://[REDACTED]@mirror.example.org:8080/b"));
        assert!(sanitized.contains("socks5h://[REDACTED]@10.0.0.5:1080"));
        assert!(sanitized.contains("ssh://[REDACTED]@[2001:db8::1]:22/repo"));
        assert!(sanitized.contains("git://[REDACTED]@git.example.org/repo"));
        assert!(sanitized.contains("ftp://[REDACTED]@ftp.example.org/file"));
        assert!(sanitized.contains("https://public.example.org/path unchanged"));
    }

    #[test]
    fn sanitize_stderr_handles_ipv6_empty_password_and_no_userinfo() {
        assert_eq!(
            sanitize_stderr("https://user:@example.org/x"),
            "https://[REDACTED]@example.org/x"
        );
        assert_eq!(
            sanitize_stderr("socks5://[2001:db8::5]:1080"),
            "socks5://[2001:db8::5]:1080"
        );
        assert_eq!(
            sanitize_stderr("https://example.org/path"),
            "https://example.org/path"
        );
        assert_eq!(
            sanitize_stderr("connecting to https://a:b@[fe80::1]/ and https://c@host/q"),
            "connecting to https://[REDACTED]@[fe80::1]/ and https://[REDACTED]@host/q"
        );
    }

    #[test]
    fn sanitize_stderr_truncates_on_utf8_boundary_with_marker() {
        let exact = "a".repeat(MAX_ERROR_STDERR_BYTES);
        assert_eq!(sanitize_stderr(&exact), exact);

        let oversized = "a".repeat(MAX_ERROR_STDERR_BYTES + 1);
        let truncated = sanitize_stderr(&oversized);
        assert!(truncated.len() <= MAX_ERROR_STDERR_BYTES);
        assert!(truncated.ends_with("...[truncated]"));

        let multibyte = "é".repeat(MAX_ERROR_STDERR_BYTES);
        let truncated = sanitize_stderr(&multibyte);
        assert!(truncated.len() <= MAX_ERROR_STDERR_BYTES);
        assert!(truncated.ends_with("...[truncated]"));
        assert!(
            truncated
                .trim_end_matches("\n...[truncated]")
                .chars()
                .all(|c| c == 'é')
        );
    }

    fn v4(s: &str) -> IpAddr {
        IpAddr::V4(s.parse().unwrap())
    }

    fn v6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse().unwrap())
    }

    #[test]
    fn non_global_ipv4_boundaries_and_public_addresses() {
        let blocked = [
            "0.0.0.0",
            "0.255.255.255",
            "10.0.0.0",
            "10.255.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.255",
            "169.254.0.0",
            "169.254.169.254",
            "169.254.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.0.0.0",
            "192.0.0.255",
            "192.0.2.0",
            "192.0.2.255",
            "192.88.99.0",
            "192.88.99.255",
            "192.168.0.0",
            "192.168.255.255",
            "198.18.0.0",
            "198.19.255.255",
            "198.51.100.0",
            "198.51.100.255",
            "203.0.113.0",
            "203.0.113.255",
            "224.0.0.0",
            "239.255.255.255",
            "240.0.0.0",
            "255.255.255.255",
        ];
        for addr in blocked {
            assert!(is_non_global_ip(v4(addr)), "{addr} should be non-global");
        }

        for addr in [
            "1.1.1.1",
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.1",
            "140.82.121.4",
            "169.253.255.255",
            "169.255.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.0",
            "192.0.3.0",
            "192.88.98.255",
            "192.88.100.0",
            "192.167.255.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.20.0.0",
            "198.51.99.255",
            "198.51.101.0",
            "203.0.112.255",
            "203.0.114.0",
            "223.255.255.255",
        ] {
            assert!(!is_non_global_ip(v4(addr)), "{addr} should be global");
        }
    }

    #[test]
    fn non_global_ipv6_boundaries_and_public_addresses() {
        let blocked = [
            "::",
            "::1",
            "::ffff:0.0.0.0",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::2",
            "::ffff",
            "64:ff9b::1",
            "64:ff9b::8.8.8.8",
            "64:ff9b:1::1",
            "100::",
            "100::1",
            "2001::1",
            "2001:0:ffff::1",
            "2001:2::1",
            "2001:2:0:ffff::1",
            "2001:db8::1",
            "2001:db8:ffff::1",
            "2002::1",
            "2002:ffff::1",
            "fc00::1",
            "fdff::1",
            "fe80::1",
            "febf::1",
            "ff00::1",
            "ff02::1",
        ];
        for addr in blocked {
            assert!(is_non_global_ip(v6(addr)), "{addr} should be non-global");
        }

        let public = [
            "::ffff:8.8.8.8",
            "64:ff9c::1",
            "64:ff9b:2::1",
            "100:0:0:1::1",
            "2001:3::1",
            "2001:db9::1",
            "2003::1",
            "2606:4700::1",
            "fbff::1",
            "fe00::1",
            "feff::1",
        ];
        for addr in public {
            assert!(!is_non_global_ip(v6(addr)), "{addr} should be global");
        }
    }

    #[test]
    fn localhost_hostname_strips_trailing_dots_and_matches_subdomains() {
        for host in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "LOCALHOST..",
            "sub.localhost",
            "sub.localhost.",
            "deep.sub.LOCALHOST..",
            "[localhost]",
        ] {
            assert!(is_localhost_hostname(host), "{host:?}");
        }
        for host in [
            "",
            ".",
            "..",
            "notlocalhost",
            "localhost.example.org",
            "my-localhost",
            "[::1]",
            "example.com",
        ] {
            assert!(!is_localhost_hostname(host), "{host:?}");
        }
    }
}
