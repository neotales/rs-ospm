//! Arch User Repository (AUR RPC v5) query/info backend paired with `pacman`
//! foreign-package listing (`-Qm`) and removal (`-R`).
//!
//! Automated AUR `PKGBUILD` execution is intentionally excluded: callers
//! should inspect snapshots obtained via [`Aur::snapshot_url`] explicitly.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use neotales_exec::Command;
use neotales_ospm_core::{
    ActionOptions, IsInstalled, List, Package, PackageName, QueryOptions, Remove, Search,
    is_localhost_hostname, is_non_global_ip,
};
use serde::Deserialize;

use crate::{bound_capture, bound_status, exec_err_to_io, sanitize_stderr, validate_cli_flags};

const DEFAULT_AUR_BASE_URL: &str = "https://aur.archlinux.org";
const MAX_RPC_JSON_BYTES: u64 = 4 * 1024 * 1024;

/// Failure while querying AUR RPC v5 or invoking `pacman`.
#[derive(Debug)]
#[non_exhaustive]
pub enum AurError {
    /// Process startup or socket error.
    Io(std::io::Error),
    /// Empty, flag-like, or unsafe query.
    InvalidQuery,
    /// Invalid or non-HTTPS AUR RPC base URL.
    InvalidBaseUrl,
    /// Unsupported `QueryOptions::extra` key.
    UnsupportedOption(String),
    /// HTTP RPC transport or size error.
    Http(String),
    /// Invalid or unexpected RPC JSON payload.
    InvalidResponse(String),
    /// `pacman` returned a non-zero exit status.
    CommandFailed {
        /// Process exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for AurError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "aur process: {err}"),
            Self::InvalidQuery => f.write_str("invalid, empty, flag-like, or unsafe aur query"),
            Self::InvalidBaseUrl => {
                f.write_str("aur base URL must use https:// (or loopback http:// for tests)")
            }
            Self::UnsupportedOption(key) => write!(f, "unsupported aur query option: {key}"),
            Self::Http(msg) => write!(f, "aur RPC request failed: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "invalid aur response: {msg}"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "pacman exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for AurError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery
            | Self::InvalidBaseUrl
            | Self::UnsupportedOption(_)
            | Self::Http(_)
            | Self::InvalidResponse(_)
            | Self::CommandFailed { .. } => None,
        }
    }
}

/// Package metadata returned by [`Aur::info`].
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct AurPackageInfo {
    /// AUR package name.
    #[serde(rename = "Name")]
    pub name: String,
    /// AUR package version (`pkgver-pkgrel`).
    #[serde(rename = "Version")]
    pub version: String,
    /// Optional human-readable description.
    #[serde(rename = "Description", default)]
    pub description: Option<String>,
    /// Package base name used for snapshot tarballs.
    #[serde(rename = "PackageBase", default)]
    pub package_base: Option<String>,
    /// Relative snapshot tarball URL path on the AUR host.
    #[serde(rename = "URLPath", default)]
    pub url_path: Option<String>,
    /// Package maintainer username, or `None` if orphaned.
    #[serde(rename = "Maintainer", default)]
    pub maintainer: Option<String>,
    /// Out-of-date UNIX timestamp if flagged.
    #[serde(rename = "OutOfDate", default)]
    pub out_of_date: Option<u64>,
}

/// Read-only AUR RPC v5 search/info backend paired with `pacman`.
#[derive(Clone, Debug)]
pub struct Aur {
    pacman_executable: PathBuf,
    rpc_base_url: String,
    assume_yes: bool,
}

impl Default for Aur {
    fn default() -> Self {
        Self::new()
    }
}

impl Aur {
    /// Creates an AUR client using `pacman` from `PATH` and `https://aur.archlinux.org`.
    pub fn new() -> Self {
        Self {
            pacman_executable: PathBuf::from("pacman"),
            rpc_base_url: DEFAULT_AUR_BASE_URL.to_owned(),
            assume_yes: false,
        }
    }

    /// Overrides the `pacman` executable used for `-Qm` listing and `-R` removal.
    pub fn with_pacman(mut self, executable: impl Into<PathBuf>) -> Self {
        self.pacman_executable = executable.into();
        self
    }

    /// Overrides the AUR base URL. Accepts `https://...` or loopback `http://127.0.0.1...` / `http://[::1]...`.
    pub fn with_rpc_base_url(mut self, base_url: impl Into<String>) -> Result<Self, AurError> {
        let raw = base_url.into();
        if raw.chars().any(char::is_control) {
            return Err(AurError::InvalidBaseUrl);
        }
        let parsed =
            reqwest::Url::parse(raw.trim_end_matches('/')).map_err(|_| AurError::InvalidBaseUrl)?;
        if !valid_rpc_base_url(&parsed) {
            return Err(AurError::InvalidBaseUrl);
        }
        self.rpc_base_url = parsed.as_str().trim_end_matches('/').to_owned();
        Ok(self)
    }

    /// Controls whether `--noconfirm` is passed when removing foreign packages.
    pub fn with_assume_yes(mut self, assume_yes: bool) -> Self {
        self.assume_yes = assume_yes;
        self
    }

    /// Configured `pacman` executable path.
    pub fn pacman_executable(&self) -> &Path {
        &self.pacman_executable
    }

    /// Configured AUR base URL.
    pub fn rpc_base_url(&self) -> &str {
        &self.rpc_base_url
    }

    /// Creates a native `pacman` [`Command`] for custom caller operations.
    pub fn command(&self) -> Command {
        Command::new(&self.pacman_executable)
    }

    /// Returns the direct `.tar.gz` snapshot URL for inspecting a package's `PKGBUILD`.
    pub fn snapshot_url(&self, package: &PackageName) -> String {
        let enc = percent_encode(package.as_str());
        format!("{}/cgit/aur.git/snapshot/{enc}.tar.gz", self.rpc_base_url)
    }

    /// Queries `/rpc/v5/info/<package>` for rich package metadata.
    pub fn info(&self, package: &PackageName) -> Result<Option<AurPackageInfo>, AurError> {
        let enc = percent_encode(package.as_str());
        let url = format!("{}/rpc/v5/info/{enc}", self.rpc_base_url);
        let parsed = self.get_rpc_json(&url)?;
        Ok(parsed.results.into_iter().next())
    }

    fn get_rpc_json(&self, url: &str) -> Result<AurRpcResponse, AurError> {
        let resp = shared_aur_client()?
            .get(url)
            .send()
            .map_err(|e| AurError::Http(e.without_url().to_string()))?;
        if !resp.status().is_success() {
            return Err(AurError::Http(format!("HTTP {}", resp.status())));
        }
        if resp
            .content_length()
            .is_some_and(|len| len > MAX_RPC_JSON_BYTES)
        {
            return Err(AurError::Http(
                "AUR RPC response exceeded 4 MiB cap".to_owned(),
            ));
        }
        let mut buf = Vec::new();
        resp.take(MAX_RPC_JSON_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| AurError::Http(e.to_string()))?;
        if buf.len() as u64 > MAX_RPC_JSON_BYTES {
            return Err(AurError::Http(
                "AUR RPC response exceeded 4 MiB cap".to_owned(),
            ));
        }
        let parsed: AurRpcResponse =
            serde_json::from_slice(&buf).map_err(|e| AurError::InvalidResponse(e.to_string()))?;
        if parsed.result_type.as_deref() == Some("error") {
            return Err(AurError::InvalidResponse(
                parsed
                    .error
                    .unwrap_or_else(|| "AUR RPC returned error result".to_owned()),
            ));
        }
        Ok(parsed)
    }
}

#[derive(Deserialize)]
struct AurRpcResponse {
    #[serde(rename = "type", default)]
    result_type: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    results: Vec<AurPackageInfo>,
}

impl Remove for Aur {
    type Error = AurError;

    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        if let Some(key) = options.extra.keys().next() {
            return Err(AurError::UnsupportedOption(key.clone()));
        }
        if options.version.is_some() {
            return Err(AurError::UnsupportedOption("version".to_owned()));
        }
        validate_flags(&options.flags)?;
        let mut cmd = self.command().arg("-R");
        if self.assume_yes {
            cmd = cmd.arg("--noconfirm");
        }
        cmd = bound_status(
            cmd.args(&options.flags)
                .arg("--")
                .arg(package.as_str())
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
        let output = cmd
            .exec()
            .map_err(|err| AurError::Io(exec_err_to_io(err)))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(AurError::CommandFailed {
                status: output.status,
                stderr: sanitize_stderr(&output.stderr),
            })
        }
    }
}

impl List for Aur {
    type Error = AurError;

    /// Lists foreign (`-Qm`) packages via `pacman`.
    fn list(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, true)?;
        validate_flags(&options.flags)?;
        let output = bound_capture(
            self.command()
                .arg("-Qm")
                .args(&options.flags)
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| AurError::Io(exec_err_to_io(err)))?;
        if !output.status.success() {
            if output.status.code() == Some(1)
                && output.stdout.is_empty()
                && output.stderr.is_empty()
            {
                return Ok(Vec::new());
            }
            return Err(AurError::CommandFailed {
                status: output.status,
                stderr: sanitize_stderr(&output.stderr),
            });
        }
        let stdout = String::from_utf8(output.stdout).map_err(|_| AurError::CommandFailed {
            status: output.status,
            stderr: b"non-UTF-8 pacman stdout".to_vec(),
        })?;
        let q_lower = query.trim().to_ascii_lowercase();
        let mut pkgs = Vec::new();
        for line in stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut cols = trimmed.split_whitespace();
            let Some(name) = cols.next() else {
                continue;
            };
            let version = cols.next().unwrap_or("").to_owned();
            if !q_lower.is_empty() && !name.to_ascii_lowercase().contains(&q_lower) {
                continue;
            }
            if options.version.as_deref().is_some_and(|v| v != version) {
                continue;
            }
            pkgs.push(Package {
                name: name.to_owned(),
                version,
                metadata: BTreeMap::new(),
            });
        }
        Ok(pkgs)
    }
}

impl IsInstalled for Aur {
    type Error = AurError;

    fn is_installed(&self, package: &PackageName) -> Result<bool, Self::Error> {
        let pkgs = self.list(package.as_str(), &QueryOptions::default())?;
        Ok(pkgs.iter().any(|p| p.name == package.as_str()))
    }
}

impl Search for Aur {
    type Error = AurError;

    fn search(&self, query: &str, options: &QueryOptions) -> Result<Vec<Package>, Self::Error> {
        reject_extra(options)?;
        validate_query(query, false)?;
        let enc = percent_encode(query);
        let url = format!("{}/rpc/v5/search/{enc}", self.rpc_base_url);
        let parsed = self.get_rpc_json(&url)?;
        let mut out = Vec::new();
        for item in parsed.results {
            if options
                .version
                .as_deref()
                .is_some_and(|w| w != item.version)
            {
                continue;
            }
            let mut metadata = BTreeMap::new();
            if let Some(desc) = item.description {
                metadata.insert("description".to_owned(), desc);
            }
            if let Some(base) = item.package_base {
                metadata.insert("package_base".to_owned(), base);
            }
            out.push(Package {
                name: item.name,
                version: item.version,
                metadata,
            });
        }
        Ok(out)
    }
}

fn shared_aur_client() -> Result<&'static reqwest::blocking::Client, AurError> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(GlobalOnlyResolver))
            .build()
            .map_err(|e| e.without_url().to_string())
    }) {
        Ok(client) => Ok(client),
        Err(msg) => Err(AurError::Http(msg.clone())),
    }
}

/// DNS resolver that rejects localhost names and any resolution returning a
/// non-global address, preventing DNS rebinding from bypassing URL validation.
struct GlobalOnlyResolver;

fn validate_resolved_addrs(addrs: &[SocketAddr]) -> Result<(), std::io::Error> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no addresses resolved",
        ));
    }
    if addrs.iter().any(|addr| is_non_global_ip(addr.ip())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to connect to a non-global address",
        ));
    }
    Ok(())
}

fn resolve_globally_routable(host: &str) -> Result<Vec<SocketAddr>, std::io::Error> {
    if is_localhost_hostname(host) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to resolve localhost hostname",
        ));
    }
    let addrs: Vec<SocketAddr> = (host, 0).to_socket_addrs()?.collect();
    validate_resolved_addrs(&addrs)?;
    Ok(addrs)
}

impl reqwest::dns::Resolve for GlobalOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let result = resolve_globally_routable(name.as_str())
            .map(|addrs| Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
            .map_err(|err| Box::new(err) as Box<dyn Error + Send + Sync>);
        Box::pin(std::future::ready(result))
    }
}

fn valid_rpc_base_url(url: &reqwest::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() || url.cannot_be_a_base() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    match url.scheme() {
        "http" => {
            is_localhost_hostname(host) || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }
        "https" => {
            if is_localhost_hostname(host) {
                return false;
            }
            match bare.parse::<IpAddr>() {
                Ok(ip) => !is_non_global_ip(ip),
                Err(_) => true,
            }
        }
        _ => false,
    }
}

fn validate_flags(flags: &[String]) -> Result<(), AurError> {
    if !validate_cli_flags(flags) {
        return Err(AurError::InvalidQuery);
    }
    Ok(())
}

fn reject_extra(options: &QueryOptions) -> Result<(), AurError> {
    if let Some(key) = options.extra.keys().next() {
        return Err(AurError::UnsupportedOption(key.clone()));
    }
    Ok(())
}

fn validate_query(query: &str, allow_empty: bool) -> Result<(), AurError> {
    if query.is_empty() {
        return if allow_empty {
            Ok(())
        } else {
            Err(AurError::InvalidQuery)
        };
    }
    if query.len() > 256
        || query == "."
        || query == ".."
        || query.starts_with('-')
        || query
            .chars()
            .any(|c| c == '\0' || c.is_control() || "&|^%<>\"`;$".contains(c))
    {
        return Err(AurError::InvalidQuery);
    }
    Ok(())
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_local_and_non_global_rpc_base_urls() {
        for bad in [
            "https://localhost",
            "https://localhost.",
            "https://sub.localhost.",
            "https://127.0.0.1",
            "https://[::1]",
            "https://10.0.0.1",
            "https://169.254.169.254",
            "https://[::ffff:127.0.0.1]",
        ] {
            let url = reqwest::Url::parse(bad).unwrap();
            assert!(!valid_rpc_base_url(&url), "{bad}");
        }
        for good in [
            "https://aur.archlinux.org",
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://[::1]:8080",
        ] {
            let url = reqwest::Url::parse(good).unwrap();
            assert!(valid_rpc_base_url(&url), "{good}");
        }
    }

    #[test]
    fn resolver_rejects_localhost_and_non_global_addresses() {
        assert!(resolve_globally_routable("localhost").is_err());
        assert!(resolve_globally_routable("localhost.").is_err());
        assert!(validate_resolved_addrs(&[]).is_err());
        for bad in [
            "127.0.0.1:80",
            "10.0.0.1:443",
            "192.168.1.1:443",
            "169.254.169.254:80",
            "[::1]:443",
        ] {
            let addr: SocketAddr = bad.parse().unwrap();
            assert!(validate_resolved_addrs(&[addr]).is_err(), "{bad}");
        }
        let good: SocketAddr = "93.184.216.34:443".parse().unwrap();
        assert!(validate_resolved_addrs(&[good]).is_ok());
    }
}
