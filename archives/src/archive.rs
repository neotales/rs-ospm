//! Verified archive download and single-file installation.
use std::cell::Cell;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitStatus;
use std::sync::OnceLock;
use std::time::Duration;

use globset::{Glob, GlobMatcher};
use neotales_exec::Command;
use regex::{Regex, RegexBuilder};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

/// Maximum memory budget for the XZ/LZMA2 stream decoder (128 MiB).
const MAX_XZ_DECODER_MEM: u64 = 128 * 1024 * 1024;
/// Maximum number of entries allowed in one ZIP archive.
const MAX_ZIP_ENTRIES: usize = 65_536;
/// Maximum compiled regex NFA and DFA size for archive selection patterns.
const MAX_REGEX_BYTES: usize = 64 * 1024;
/// Maximum number of HTTPS redirects followed for one download.
const MAX_REDIRECTS: usize = 10;

/// Maximum compressed download size in bytes.
pub const DEFAULT_DOWNLOAD_LIMIT: u64 = 512 * 1024 * 1024;
/// Maximum installed executable size in bytes.
pub const DEFAULT_FILE_LIMIT: u64 = 256 * 1024 * 1024;
/// Maximum total decompressed tar scan work in bytes.
///
/// This budget covers headers, padding, metadata and skipped members, and is
/// shared by the executable and archive-script selections of one install.
pub const DEFAULT_SCAN_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
/// Maximum bytes buffered for one GNU long-name or long-link metadata member.
/// Larger metadata is rejected before it is read into memory. PAX extended
/// headers, local or global, and GNU sparse members are rejected rather than
/// parsed.
pub const DEFAULT_METADATA_LIMIT: u64 = 64 * 1024;

/// Supported archive formats. `tar.xz` is the XZ-compressed tar format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// ZIP archive.
    Zip,
    /// Uncompressed tar.
    Tar,
    /// Gzip-compressed tar.
    TarGz,
    /// XZ-compressed tar.
    TarXz,
    /// Bzip2-compressed tar.
    TarBz2,
}

/// Select an archive member by matching its entire path.
#[derive(Clone, Debug)]
pub enum Selector {
    /// Glob pattern, using `/` as the archive path separator.
    Glob(String),
    /// Regular expression; add anchors to require a full-path match.
    Regex(String),
}

/// An explicitly requested command to run after installation.
///
/// This command is not run through a shell. It can execute arbitrary code
/// with the caller's privileges; only use trusted commands and arguments.
#[derive(Clone, Debug)]
pub struct PostInstall {
    /// Program path or executable resolved through PATH.
    pub program: PathBuf,
    /// Arguments passed directly to the program.
    pub args: Vec<OsString>,
}

/// A script that the archive itself provides, selected for explicit execution.
///
/// The script runs only as part of a checksum-verified installation
/// ([`install_https`] or [`install_reader`]); [`install_verified_archive`]
/// rejects it because that function does not check the archive digest.
///
/// Before anything runs, the selected member must be exactly one regular file
/// (links and special files are rejected), its path must be relative without
/// `..` components, and its extracted size is bounded by
/// [`InstallOptions::max_file_bytes`]. The member is validated and staged
/// before the destination is written; it executes after the executable is
/// installed and before [`InstallOptions::post_install`]. The script is written
/// to a private temporary directory and executed directly with
/// [`std::process::Command`] without an explicit shell wrapper. On Unix
/// the member must begin with `#!` and name an absolute interpreter, which may
/// itself be a shell. Platform execution mechanisms can use shell fallbacks.
/// Archive-script execution is not currently supported on non-Unix platforms.
/// The script
/// inherits the caller's environment and privileges and may do anything the
/// caller can, so only request one from an archive and checksum you trust.
///
/// The selector is used verbatim: [`InstallOptions::normalize_exe_suffix`] does
/// not apply to archive-script selectors.
#[derive(Clone, Debug)]
pub struct ArchiveScript {
    /// Glob or regular expression selecting exactly one regular file.
    pub selector: Selector,
    /// Arguments passed directly to the script.
    pub args: Vec<OsString>,
}

impl ArchiveScript {
    /// Select an archive-provided script with no arguments.
    pub fn new(selector: Selector) -> Self {
        Self {
            selector,
            args: Vec::new(),
        }
    }
}

/// Options for one verified archive installation.
#[derive(Clone, Debug)]
pub struct InstallOptions {
    /// Archive format; supplied explicitly rather than inferred from an untrusted URL.
    pub format: Format,
    /// Glob or regular expression identifying exactly one regular file.
    pub grep: Selector,
    /// Destination filename; if absent, use the selected member's filename.
    pub rename: Option<String>,
    /// Existing directory in which to install the file.
    pub target_dir: PathBuf,
    /// Expected SHA-256 digest as 64 hexadecimal characters.
    pub sha256: String,
    /// Download limit in bytes.
    pub max_download_bytes: u64,
    /// Extracted file limit in bytes.
    pub max_file_bytes: u64,
    /// Maximum decompressed tar bytes read across all member selections,
    /// including skipped members, headers, padding and metadata.
    pub max_scan_bytes: u64,
    /// Maximum bytes buffered for one GNU long-name or long-link metadata
    /// member. Larger metadata is rejected before it is read into memory.
    /// PAX extended headers, local or global, and GNU sparse members are
    /// rejected rather than parsed.
    pub max_metadata_bytes: u64,
    /// Remove a trailing `.exe` from the executable selector, rename and
    /// selected filename on non-Windows systems. Enabled by default, which is
    /// the existing behaviour. Disable it when the selector is exact and the
    /// archive really contains an `.exe` member, so grep and rename are used
    /// untouched. Archive-script selectors are never rewritten either way.
    pub normalize_exe_suffix: bool,
    /// Optional command run only after successful installation.
    pub post_install: Option<PostInstall>,
    /// Optional archive-provided script to extract and execute after
    /// installation. Absent by default: running an archive script is opt-in.
    /// It is rejected by [`install_verified_archive`], which does not verify
    /// the checksum, and runs before `post_install`.
    pub archive_script: Option<ArchiveScript>,
}

impl InstallOptions {
    /// Construct options with bounded download and extraction limits.
    pub fn new(
        format: Format,
        grep: Selector,
        target_dir: impl Into<PathBuf>,
        sha256: impl Into<String>,
    ) -> Self {
        Self {
            format,
            grep,
            rename: None,
            target_dir: target_dir.into(),
            sha256: sha256.into(),
            max_download_bytes: DEFAULT_DOWNLOAD_LIMIT,
            max_file_bytes: DEFAULT_FILE_LIMIT,
            max_scan_bytes: DEFAULT_SCAN_LIMIT,
            max_metadata_bytes: DEFAULT_METADATA_LIMIT,
            normalize_exe_suffix: true,
            post_install: None,
            archive_script: None,
        }
    }
}

/// An installation or verification failure.
#[derive(Debug)]
pub enum InstallError {
    /// An input or destination was invalid.
    Invalid(&'static str),
    /// A pattern could not be compiled.
    Pattern(String),
    /// The archive, destination, or command could not be read or written.
    Io(io::Error),
    /// HTTPS request or response failed.
    Http(reqwest::Error),
    /// ZIP decoding failed.
    Zip(zip::result::ZipError),
    /// The supplied digest did not match the downloaded bytes.
    ChecksumMismatch,
    /// The requested size limit was exceeded.
    SizeLimit,
    /// The decompressed tar scan budget was exhausted.
    ScanLimit,
    /// No regular archive entry matched.
    NoMatch,
    /// More than one regular archive entry matched.
    MultipleMatches,
    /// The explicit post-install command failed after the file was installed.
    PostInstallFailed {
        /// Exit status returned by the command.
        status: ExitStatus,
        /// Destination that was already installed.
        installed: PathBuf,
    },
    /// The explicit post-install command could not be started after the file
    /// was installed.
    PostInstallSpawnFailed {
        /// Spawn failure.
        source: io::Error,
        /// Destination that was already installed.
        installed: PathBuf,
    },
    /// The explicitly requested archive script failed to run successfully.
    ScriptFailed {
        /// Exit status returned by the script.
        status: ExitStatus,
        /// Destination that was already installed.
        installed: PathBuf,
    },
    /// The explicitly requested archive script could not be started after the
    /// file was installed.
    ScriptSpawnFailed {
        /// Spawn failure.
        source: io::Error,
        /// Destination that was already installed.
        installed: PathBuf,
    },
}
impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "invalid archive installation: {e}"),
            Self::Pattern(e) => write!(f, "invalid selection pattern: {e}"),
            Self::Io(e) => write!(f, "archive I/O: {e}"),
            Self::Http(e) => write!(f, "archive download: {e}"),
            Self::Zip(e) => write!(f, "ZIP archive: {e}"),
            Self::ChecksumMismatch => f.write_str("archive SHA-256 checksum mismatch"),
            Self::SizeLimit => f.write_str("archive size limit exceeded"),
            Self::ScanLimit => f.write_str("archive scan limit exceeded"),
            Self::NoMatch => f.write_str("no archive member matched"),
            Self::MultipleMatches => f.write_str("multiple archive members matched"),
            Self::PostInstallFailed { status, installed } => write!(
                f,
                "post-install command failed after installing {}: {status}",
                installed.display()
            ),
            Self::PostInstallSpawnFailed { source, installed } => write!(
                f,
                "post-install command could not start after installing {}: {source}",
                installed.display()
            ),
            Self::ScriptFailed { status, installed } => write!(
                f,
                "archive script failed after installing {}: {status}",
                installed.display()
            ),
            Self::ScriptSpawnFailed { source, installed } => write!(
                f,
                "archive script could not start after installing {}: {source}",
                installed.display()
            ),
        }
    }
}
impl Error for InstallError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Http(e) => Some(e),
            Self::Zip(e) => Some(e),
            Self::PostInstallSpawnFailed { source, .. } => Some(source),
            Self::ScriptSpawnFailed { source, .. } => Some(source),
            _ => None,
        }
    }
}
impl From<io::Error> for InstallError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<zip::result::ZipError> for InstallError {
    fn from(e: zip::result::ZipError) -> Self {
        Self::Zip(e)
    }
}

enum Matcher {
    Glob(GlobMatcher),
    Regex(Regex),
}
impl Matcher {
    fn new(selector: &Selector) -> Result<Self, InstallError> {
        match selector {
            Selector::Glob(pattern) => Glob::new(pattern)
                .map(|x| Self::Glob(x.compile_matcher()))
                .map_err(|e| InstallError::Pattern(e.to_string())),
            Selector::Regex(pattern) => RegexBuilder::new(pattern)
                .size_limit(MAX_REGEX_BYTES)
                .dfa_size_limit(MAX_REGEX_BYTES)
                .build()
                .map(Self::Regex)
                .map_err(|e| InstallError::Pattern(e.to_string())),
        }
    }
    fn matches(&self, path: &str) -> bool {
        match self {
            Self::Glob(m) => m.is_match(path),
            Self::Regex(m) => m.is_match(path),
        }
    }
}

/// Remove a trailing `.exe` that is used as a literal filename suffix.
///
/// Only the suffix is considered: names such as `tool.exe.bak` and
/// `tool.exe-backup` keep their embedded `.exe`.
fn strip_exe_suffix(name: &str) -> &str {
    if cfg!(windows) {
        name
    } else {
        name.strip_suffix(".exe").unwrap_or(name)
    }
}

/// Rewrite an executable selector's intended `.exe` suffix on non-Windows.
///
/// A glob may end in `.exe` (literal) or `\.exe` (escaped); a regex may end in
/// `\.exe` optionally followed by `$`. Embedded or arbitrary `.exe` text is
/// left alone, and a rewrite that would not compile is discarded. Callers must
/// not apply this to archive-script selectors.
fn normalize_selector(selector: &Selector) -> Selector {
    if cfg!(windows) {
        return selector.clone();
    }
    match selector {
        Selector::Glob(pattern) => {
            let stripped = pattern
                .strip_suffix(r"\.exe")
                .or_else(|| pattern.strip_suffix(".exe"));
            match stripped {
                Some(stripped)
                    if !stripped.is_empty()
                        && !stripped.ends_with(['/', '*', '?'])
                        && Glob::new(stripped).is_ok() =>
                {
                    Selector::Glob(stripped.to_owned())
                }
                _ => selector.clone(),
            }
        }
        Selector::Regex(pattern) => {
            let (body, anchor) = match pattern.strip_suffix('$') {
                Some(body) => (body, "$"),
                None => (pattern.as_str(), ""),
            };
            match body.strip_suffix(r"\.exe") {
                Some(body) if !body.is_empty() => Selector::Regex(format!("{body}{anchor}")),
                _ => selector.clone(),
            }
        }
    }
}

/// Shared decompressed-byte budget for tar scanning.
///
/// Tar streams do not allow random access, so selecting one member still reads
/// every preceding header and skips every preceding member. The budget counts
/// all of those decompressed bytes, across every scan of one install.
struct ScanBudget(Cell<u64>);

impl ScanBudget {
    fn new(bytes: u64) -> Self {
        Self(Cell::new(bytes))
    }

    fn charge(&self, bytes: u64) -> Result<(), InstallError> {
        let remaining = self.budget_remaining();
        if bytes > remaining {
            self.0.set(0);
            return Err(InstallError::ScanLimit);
        }
        self.0.set(remaining - bytes);
        Ok(())
    }

    fn budget_remaining(&self) -> u64 {
        self.0.get()
    }
}

/// Marker for a scan-budget failure inside otherwise generic I/O errors.
#[derive(Debug)]
struct ScanLimitHit;

impl fmt::Display for ScanLimitHit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("archive scan limit exceeded")
    }
}
impl Error for ScanLimitHit {}

fn scan_limit_error() -> io::Error {
    io::Error::other(ScanLimitHit)
}

fn is_scan_limit(error: &(dyn Error + 'static)) -> bool {
    let mut next = Some(error);
    while let Some(error) = next {
        if error.is::<ScanLimitHit>() {
            return true;
        }
        // `io::Error` keeps a custom payload reachable through `get_ref` but,
        // on the current standard library, does not expose it via `source`.
        if let Some(io) = error.downcast_ref::<io::Error>()
            && io.get_ref().is_some_and(|inner| inner.is::<ScanLimitHit>())
        {
            return true;
        }
        next = error.source();
    }
    false
}

fn tar_io(error: io::Error) -> InstallError {
    if is_scan_limit(&error) {
        InstallError::ScanLimit
    } else {
        InstallError::Io(error)
    }
}

/// Reader wrapper that charges every byte read against a shared budget.
///
/// The wrapper never silently reports EOF to hide the limit: at the boundary it
/// probes one byte and returns an error when data remains, so a truncated scan
/// cannot be mistaken for a complete archive.
struct LimitedReader<'a, R> {
    inner: R,
    budget: &'a ScanBudget,
}

impl<R: Read> Read for LimitedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.budget.0.get();
        if remaining == 0 {
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe) {
                Ok(0) => Ok(0),
                Ok(_) => Err(scan_limit_error()),
                Err(error) => Err(error),
            };
        }
        let cap = buf
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let count = self.inner.read(&mut buf[..cap])?;
        self.budget.0.set(remaining - count as u64);
        Ok(count)
    }
}

fn is_reserved_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub(crate) fn is_safe_filename(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && !is_reserved_windows_name(name)
}

fn validate_name(name: &str) -> Result<&str, InstallError> {
    if is_safe_filename(name) {
        Ok(name)
    } else {
        Err(InstallError::Invalid(
            "destination must be a single filename",
        ))
    }
}

fn validate_digest(digest: &str) -> Result<[u8; 32], InstallError> {
    let bytes = digest.as_bytes();
    if bytes.len() != 64 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err(InstallError::Invalid(
            "SHA-256 must be 64 hexadecimal characters",
        ));
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_nibble(bytes[i * 2]);
        let lo = hex_nibble(bytes[i * 2 + 1]);
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

const fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

fn constant_time_eq_32(a: &[u8], b: &[u8; 32]) -> bool {
    if a.len() != 32 {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_forbidden_ipv4(ip: std::net::Ipv4Addr, allow_loopback: bool) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    if ip.is_loopback() {
        return !allow_loopback;
    }
    ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || is_cgnat
}

fn is_forbidden_ip(ip: std::net::IpAddr, allow_loopback: bool) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_forbidden_ipv4(v4, allow_loopback),
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_forbidden_ipv4(v4, allow_loopback);
            }
            if v6.is_loopback() {
                return !allow_loopback;
            }
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

pub(crate) fn validate_https_url(url: &reqwest::Url, allow_loopback: bool) -> bool {
    if url.scheme() != "https"
        || url.cannot_be_a_base()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.is_empty() {
        return false;
    }
    let bare_ip = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare_ip.parse::<std::net::IpAddr>() {
        return !is_forbidden_ip(ip, allow_loopback);
    }
    allow_loopback
        || (!host.eq_ignore_ascii_case("localhost")
            && !host.to_ascii_lowercase().ends_with(".localhost"))
}

fn shared_https_client() -> Result<&'static reqwest::blocking::Client, InstallError> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() > MAX_REDIRECTS
                    || !validate_https_url(attempt.url(), false)
                {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .map_err(|e| e.without_url().to_string())
    }) {
        Ok(client) => Ok(client),
        Err(_) => Err(InstallError::Invalid("failed to initialize HTTPS client")),
    }
}

/// Download over HTTPS, verify SHA-256, and install exactly one regular file.
///
/// Redirects are restricted to HTTPS. The destination must not exist. This
/// function is blocking and never elevates privileges. If a post-install
/// command or an explicitly requested [`InstallOptions::archive_script`]
/// fails, the installed file remains in place. Archive scripts run only after
/// the checksum matches.
pub fn install_https(url: &str, options: &InstallOptions) -> Result<PathBuf, InstallError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| InstallError::Invalid("invalid URL"))?;
    if parsed.scheme() != "https" {
        return Err(InstallError::Invalid("HTTPS is required"));
    }
    if !validate_https_url(&parsed, false) {
        return Err(InstallError::Invalid(
            "HTTPS URL must not embed credentials or target private addresses",
        ));
    }
    validate_digest(&options.sha256)?;
    let client = shared_https_client()?;
    let response = client
        .get(parsed)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|e| InstallError::Http(e.without_url()))?;
    if !response.status().is_success() {
        return Err(InstallError::Invalid("HTTPS redirect was not followed"));
    }
    if response
        .content_length()
        .is_some_and(|len| len > options.max_download_bytes)
    {
        return Err(InstallError::SizeLimit);
    }
    install_reader(response, options)
}

/// Verify a local or caller-provided archive stream, then install one file.
///
/// The stream is bounded by `max_download_bytes` and is never unpacked before
/// its SHA-256 matches. This method does not authenticate the source of the
/// caller-provided checksum. Tar scanning is bounded by `max_scan_bytes`, which
/// counts skipped members and headers and is shared with an
/// [`InstallOptions::archive_script`] selection. An archive script runs only
/// after the digest matches and is bounded by `max_file_bytes`.
pub fn install_reader(
    mut reader: impl Read,
    options: &InstallOptions,
) -> Result<PathBuf, InstallError> {
    let expected = validate_digest(&options.sha256)?;
    let mut archive = NamedTempFile::new()?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or(InstallError::SizeLimit)?;
        if total > options.max_download_bytes {
            return Err(InstallError::SizeLimit);
        }
        hasher.update(&buffer[..count]);
        archive.write_all(&buffer[..count])?;
    }
    if !constant_time_eq_32(&hasher.finalize(), &expected) {
        return Err(InstallError::ChecksumMismatch);
    }
    archive.rewind()?;
    install_inner(archive.as_file_mut(), options)
}

/// Install from an already verified local archive.
///
/// This function does not verify `options.sha256`; use [`install_https`] for
/// downloads. No archive paths are extracted directly to the filesystem. For
/// the same reason it rejects [`InstallOptions::archive_script`], because an
/// archive-provided script must only run after a checksum match.
pub fn install_verified_archive(
    file: &mut File,
    options: &InstallOptions,
) -> Result<PathBuf, InstallError> {
    if options.archive_script.is_some() {
        return Err(InstallError::Invalid(
            "archive scripts require a checksum-verified install",
        ));
    }
    install_inner(file, options)
}

fn install_inner(file: &mut File, options: &InstallOptions) -> Result<PathBuf, InstallError> {
    let grep = if options.normalize_exe_suffix {
        normalize_selector(&options.grep)
    } else {
        options.grep.clone()
    };
    let matcher = Matcher::new(&grep)?;
    if let Some(name) = &options.rename {
        let name = if options.normalize_exe_suffix {
            strip_exe_suffix(name)
        } else {
            name
        };
        validate_name(name)?;
    }
    let scan = ScanBudget::new(options.max_scan_bytes);
    let mut staged = NamedTempFile::new_in(&options.target_dir)?;
    let mut script_stage: Option<(Matcher, tempfile::TempDir, NamedTempFile)> =
        match &options.archive_script {
            Some(script) => {
                #[cfg(not(unix))]
                {
                    let _ = script;
                    return Err(InstallError::Invalid(
                        "archive scripts are not supported on this platform",
                    ));
                }
                #[cfg(unix)]
                {
                    let matcher = Matcher::new(&script.selector)?;
                    let dir = tempfile::TempDir::new()?;
                    let staged = NamedTempFile::new_in(dir.path())?;
                    Some((matcher, dir, staged))
                }
            }
            None => None,
        };
    let script_ref = script_stage.as_mut().map(|(m, _, f)| (&*m, f));
    let selected = select_members(file, options, &matcher, &mut staged, script_ref, &scan)?;
    let finalized_script = match script_stage {
        Some((_, dir, script_staged)) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut script_staged = script_staged;
                script_staged
                    .as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o700))?;
                validate_shebang(script_staged.as_file_mut())?;
                script_staged.as_file().flush()?;
                Some((dir, script_staged.into_temp_path()))
            }
            #[cfg(not(unix))]
            {
                let _ = (dir, script_staged);
                None
            }
        }
        None => None,
    };
    let name = options.rename.as_deref().unwrap_or(&selected);
    let name = if options.normalize_exe_suffix {
        strip_exe_suffix(name)
    } else {
        name
    };
    validate_name(name)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    let target = options.target_dir.join(name);
    staged
        .persist_noclobber(&target)
        .map_err(|e| InstallError::Io(e.error))?;
    if let (Some(script), Some((dir, staged))) = (&options.archive_script, finalized_script) {
        run_script(&dir, &staged, script, &target)?;
    }
    if let Some(command) = &options.post_install {
        let status = run_command(&command.program, &command.args, None).map_err(|source| {
            InstallError::PostInstallSpawnFailed {
                source,
                installed: target.clone(),
            }
        })?;
        if !status.success() {
            return Err(InstallError::PostInstallFailed {
                status,
                installed: target,
            });
        }
    }
    Ok(target)
}

fn select_members(
    file: &mut File,
    options: &InstallOptions,
    matcher: &Matcher,
    dest: &mut NamedTempFile,
    script: Option<(&Matcher, &mut NamedTempFile)>,
    scan: &ScanBudget,
) -> Result<String, InstallError> {
    file.rewind()?;
    match options.format {
        Format::Zip => select_zip(file, matcher, dest, script, options.max_file_bytes, scan),
        Format::Tar => select_tar(
            file,
            matcher,
            dest,
            script,
            options.max_file_bytes,
            options.max_metadata_bytes,
            scan,
        ),
        Format::TarGz => select_tar(
            flate2::read::GzDecoder::new(file),
            matcher,
            dest,
            script,
            options.max_file_bytes,
            options.max_metadata_bytes,
            scan,
        ),
        Format::TarXz => {
            let stream = xz2::stream::Stream::new_stream_decoder(MAX_XZ_DECODER_MEM, 0)
                .map_err(|e| InstallError::Io(io::Error::other(e)))?;
            select_tar(
                xz2::read::XzDecoder::new_stream(file, stream),
                matcher,
                dest,
                script,
                options.max_file_bytes,
                options.max_metadata_bytes,
                scan,
            )
        }
        Format::TarBz2 => select_tar(
            bzip2::read::BzDecoder::new(file),
            matcher,
            dest,
            script,
            options.max_file_bytes,
            options.max_metadata_bytes,
            scan,
        ),
    }
}

/// Require a `#!` line that names an absolute interpreter.
///
/// `execvp` falls back to `/bin/sh` when an `execve` call reports `ENOEXEC`,
/// which can run a shebang-less file through a shell. A bare `#!` line can do
/// the same, so both are rejected here.
#[cfg(unix)]
fn validate_shebang(file: &mut File) -> Result<(), InstallError> {
    file.rewind()?;
    let mut head = Vec::new();
    (&*file)
        .take(256)
        .read_to_end(&mut head)
        .map_err(InstallError::Io)?;
    let line = head.strip_prefix(b"#!").ok_or(InstallError::Invalid(
        "archive script must begin with a shebang",
    ))?;
    let line = line.split(|b| *b == b'\n').next().unwrap_or(line);
    let interpreter = line
        .split(|b| matches!(*b, b' ' | b'\t' | b'\r'))
        .find(|part| !part.is_empty());
    match interpreter {
        Some(path) if path.starts_with(b"/") => Ok(()),
        _ => Err(InstallError::Invalid(
            "archive script shebang must name an absolute interpreter",
        )),
    }
}

/// Execute a prepared archive script without an explicit shell wrapper.
///
/// `args` are passed verbatim and the private temporary directory is the
/// working directory; the caller's environment is inherited. Failures carry the
/// destination that was already installed, because installation happens before
/// the script runs.
fn run_script(
    dir: &tempfile::TempDir,
    staged: &tempfile::TempPath,
    script: &ArchiveScript,
    installed: &Path,
) -> Result<(), InstallError> {
    let status = run_command(staged, &script.args, Some(dir.path())).map_err(|source| {
        InstallError::ScriptSpawnFailed {
            source,
            installed: installed.to_path_buf(),
        }
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(InstallError::ScriptFailed {
            status,
            installed: installed.to_path_buf(),
        })
    }
}

/// Start a command, retrying the transient `ETXTBSY` race.
///
/// The script handle is closed before execution, but another thread in the
/// same process can fork while a writable descriptor is briefly inherited,
/// leaving the inode write-busy until that child execs. A bounded retry turns
/// that race into a short wait instead of failing a valid script.
fn run_command(
    program: impl AsRef<OsStr>,
    args: &[OsString],
    current_dir: Option<&Path>,
) -> io::Result<ExitStatus> {
    const RETRIES: u32 = 20;
    let mut attempts = 0;
    loop {
        let mut command = Command::new(program.as_ref()).args(args);
        if let Some(dir) = current_dir {
            command = command.current_dir(dir);
        }
        match command.status().map_err(exec_err_to_io) {
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy && attempts < RETRIES =>
            {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

fn exec_err_to_io(err: neotales_exec::Error) -> io::Error {
    match err {
        neotales_exec::Error::Spawn { source, .. } | neotales_exec::Error::Wait { source, .. } => {
            source
        }
        other => io::Error::other(other),
    }
}

fn basename(path: &str) -> Result<String, InstallError> {
    if path.starts_with('/') || path.contains('\\') || path.split('/').any(|part| part == "..") {
        return Err(InstallError::Invalid("unsafe archive member path"));
    }
    let name = path
        .rsplit('/')
        .next()
        .ok_or(InstallError::Invalid("missing archive filename"))?;
    validate_name(name)?;
    Ok(name.to_owned())
}

fn copy_bounded(
    reader: &mut impl Read,
    dest: &mut NamedTempFile,
    max: u64,
) -> Result<(), InstallError> {
    let copied = io::copy(&mut reader.take(max.saturating_add(1)), dest).map_err(tar_io)?;
    if copied > max {
        return Err(InstallError::SizeLimit);
    }
    Ok(())
}

fn select_zip(
    file: &mut File,
    matcher: &Matcher,
    dest: &mut NamedTempFile,
    mut script: Option<(&Matcher, &mut NamedTempFile)>,
    max: u64,
    scan: &ScanBudget,
) -> Result<String, InstallError> {
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(InstallError::Invalid(
            "ZIP archive exceeds maximum entry count",
        ));
    }
    // zip indexes entries by name, so duplicate central-directory entries would
    // otherwise be hidden from the exactly-one-match check below.
    if archive.has_duplicate_names() {
        return Err(InstallError::Invalid("duplicate ZIP member names"));
    }
    let mut selected = None;
    let mut script_selected = false;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name()?;
        scan.charge((name.len() as u64).saturating_add(46))?;
        let is_dir = entry.is_dir();
        let matched_main = !is_dir && matcher.matches(&name);
        let matched_script = !is_dir && script.as_ref().is_some_and(|(m, _)| m.matches(&name));
        if !matched_main && !matched_script {
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 != 0 && mode & 0o170000 != 0o100000)
        {
            return Err(InstallError::Invalid(
                "selected ZIP member is not a regular file",
            ));
        }
        if matched_script {
            if script_selected {
                return Err(InstallError::MultipleMatches);
            }
            let _ = basename(&name)?;
            script_selected = true;
        }
        if matched_main {
            if selected.is_some() {
                return Err(InstallError::MultipleMatches);
            }
            selected = Some(basename(&name)?);
        }
        let mut limited = LimitedReader {
            inner: &mut entry,
            budget: scan,
        };
        if matched_main {
            copy_bounded(&mut limited, dest, max)?;
            if matched_script && let Some((_, script_dest)) = script.as_mut() {
                dest.as_file_mut().rewind()?;
                copy_bounded(&mut *dest.as_file_mut(), script_dest, max)?;
                dest.as_file_mut().rewind()?;
            }
        } else if matched_script && let Some((_, script_dest)) = script.as_mut() {
            copy_bounded(&mut limited, script_dest, max)?;
        }
    }
    if script.is_some() && !script_selected {
        return Err(InstallError::NoMatch);
    }
    selected.ok_or(InstallError::NoMatch)
}

fn select_tar(
    reader: impl Read,
    matcher: &Matcher,
    dest: &mut NamedTempFile,
    mut script: Option<(&Matcher, &mut NamedTempFile)>,
    max: u64,
    metadata_limit: u64,
    scan: &ScanBudget,
) -> Result<String, InstallError> {
    let mut archive = tar::Archive::new(LimitedReader {
        inner: reader,
        budget: scan,
    });
    let mut selected = None;
    let mut script_selected = false;
    // GNU long names describe the next member. Parse them ourselves instead of
    // letting `tar` buffer them: `Entries` reads those metadata bodies into a
    // `Vec` with no memory bound.
    let mut pending_name: Option<Vec<u8>> = None;
    for entry in archive.entries().map_err(tar_io)?.raw(true) {
        let mut entry = entry.map_err(tar_io)?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_gnu_longname() {
            if pending_name.is_some() {
                return Err(InstallError::Invalid(
                    "two long names describe the same archive member",
                ));
            }
            let size = entry.size();
            pending_name = Some(read_tar_metadata(&mut entry, size, metadata_limit)?);
            continue;
        }
        if entry_type.is_gnu_longlink() {
            check_metadata_size(entry.size(), metadata_limit)?;
            continue;
        }
        if entry_type.is_pax_local_extensions() || entry_type.is_pax_global_extensions() {
            // PAX-aware readers apply local and global `path`/`size` records,
            // which can change member identity and the bytes of the next
            // member. Raw mode cannot reproduce that safely, so reject both.
            return Err(InstallError::Invalid(
                "PAX extended tar metadata is not supported",
            ));
        }
        if entry_type.is_gnu_sparse() {
            return Err(InstallError::Invalid(
                "GNU sparse tar members are not supported",
            ));
        }
        let path = match pending_name.take() {
            Some(bytes) => longname_to_string(bytes)?,
            None => entry
                .path()
                .map_err(tar_io)?
                .to_str()
                .ok_or(InstallError::Invalid("archive path is not UTF-8"))?
                .to_owned(),
        };
        let matched_main = matcher.matches(&path);
        let matched_script = script.as_ref().is_some_and(|(m, _)| m.matches(&path));
        if !matched_main && !matched_script {
            continue;
        }
        if !entry_type.is_file() {
            return Err(InstallError::Invalid(
                "selected tar member is not a regular file",
            ));
        }
        if matched_script {
            if script_selected {
                return Err(InstallError::MultipleMatches);
            }
            let _ = basename(&path)?;
            script_selected = true;
        }
        if matched_main {
            if selected.is_some() {
                return Err(InstallError::MultipleMatches);
            }
            selected = Some(basename(&path)?);
            copy_bounded(&mut entry, dest, max)?;
            if matched_script && let Some((_, script_dest)) = script.as_mut() {
                dest.as_file_mut().rewind()?;
                copy_bounded(&mut *dest.as_file_mut(), script_dest, max)?;
                dest.as_file_mut().rewind()?;
            }
        } else if matched_script && let Some((_, script_dest)) = script.as_mut() {
            copy_bounded(&mut entry, script_dest, max)?;
        }
    }
    if pending_name.is_some() {
        return Err(InstallError::Invalid(
            "archive metadata does not describe a member",
        ));
    }
    if script.is_some() && !script_selected {
        return Err(InstallError::NoMatch);
    }
    selected.ok_or(InstallError::NoMatch)
}

fn check_metadata_size(size: u64, limit: u64) -> Result<(), InstallError> {
    if size > limit {
        return Err(InstallError::Invalid(
            "tar metadata exceeds the configured memory limit",
        ));
    }
    Ok(())
}

/// Read one GNU metadata body, rejecting it before buffering when its header
/// size is over the limit.
fn read_tar_metadata(
    entry: &mut impl Read,
    size: u64,
    limit: u64,
) -> Result<Vec<u8>, InstallError> {
    check_metadata_size(size, limit)?;
    let mut data = Vec::new();
    entry
        .take(limit.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(tar_io)?;
    if data.len() as u64 > limit {
        return Err(InstallError::Invalid(
            "tar metadata exceeds the configured memory limit",
        ));
    }
    Ok(data)
}

fn longname_to_string(mut bytes: Vec<u8>) -> Result<String, InstallError> {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.contains(&0) {
        return Err(InstallError::Invalid("archive path contains NUL byte"));
    }
    String::from_utf8(bytes).map_err(|_| InstallError::Invalid("archive path is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::{constant_time_eq_32, normalize_selector, validate_https_url, validate_name};

    #[test]
    fn validate_https_url_blocks_ssrf_and_credentials() {
        for blocked in [
            "http://example.com/a",
            "https://user@example.com/a",
            "https://:pass@example.com/a",
            "https://127.0.0.1/a",
            "https://169.254.169.254/latest",
            "https://10.0.0.1/a",
            "https://[::1]/a",
            "https://localhost/a",
            "https://sub.localhost/a",
        ] {
            let url = reqwest::Url::parse(blocked).unwrap();
            assert!(!validate_https_url(&url, false), "{blocked}");
        }
        let ok = reqwest::Url::parse("https://objects.githubusercontent.com/file").unwrap();
        assert!(validate_https_url(&ok, false));
        let loopback = reqwest::Url::parse("https://127.0.0.1/file").unwrap();
        assert!(validate_https_url(&loopback, true));
    }

    #[test]
    fn validate_name_rejects_reserved_and_trailing_dots_or_spaces() {
        for bad in [
            "CON", "nul.txt", "LPT1.exe", "foo.", "foo ", "a\tb", "a\x7fb",
        ] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
        assert!(validate_name("tool-1.0.exe").is_ok());
    }

    #[test]
    fn normalize_selector_does_not_turn_star_exe_into_wildcard() {
        use super::Selector;
        assert!(matches!(
            normalize_selector(&Selector::Glob("*.exe".to_owned())),
            Selector::Glob(ref pattern) if pattern == "*.exe"
        ));
        assert!(matches!(
            normalize_selector(&Selector::Glob("dir/*.exe".to_owned())),
            Selector::Glob(ref pattern) if pattern == "dir/*.exe"
        ));
        #[cfg(not(windows))]
        assert!(matches!(
            normalize_selector(&Selector::Glob("tool.exe".to_owned())),
            Selector::Glob(ref pattern) if pattern == "tool"
        ));
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq_32(&[7; 32], &[7; 32]));
        let mut other = [7; 32];
        other[31] = 8;
        assert!(!constant_time_eq_32(&[7; 32], &other));
    }
}
