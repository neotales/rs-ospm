//! Explicit process-based FreeBSD Ports build & query backend.
//!
//! Building a FreeBSD port compiles from upstream source and runs upstream port
//! Makefiles. Operations here remain explicit and separate from binary `pkg`.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output};
use neotales_ospm_core::Package;

use crate::{bound_capture, bound_status, exec_err_to_io, sanitize_stderr};

const DEFAULT_PORTS_DIR: &str = "/usr/ports";

/// Validated `<category>/<port>` origin inside the FreeBSD Ports tree.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PortOrigin {
    category: String,
    port: String,
    origin: String,
}

impl PortOrigin {
    /// Parses and validates a `<category>/<port>` origin (e.g. `sysutils/ripgrep`).
    pub fn new(raw: impl Into<String>) -> Result<Self, InvalidPortOrigin> {
        let origin = raw.into();
        let Some((cat, port)) = origin.split_once('/') else {
            return Err(InvalidPortOrigin);
        };
        if port.contains('/') || !valid_segment(cat) || !valid_segment(port) {
            return Err(InvalidPortOrigin);
        }
        Ok(Self {
            category: cat.to_owned(),
            port: port.to_owned(),
            origin,
        })
    }

    /// Port category (e.g. `"sysutils"`).
    pub fn category(&self) -> &str {
        &self.category
    }

    /// Port directory name (e.g. `"ripgrep"`).
    pub fn port(&self) -> &str {
        &self.port
    }

    /// Combined `<category>/<port>` string.
    pub fn as_str(&self) -> &str {
        &self.origin
    }
}

impl fmt::Display for PortOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.origin)
    }
}

/// Port origin failed validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidPortOrigin;

impl fmt::Display for InvalidPortOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid FreeBSD port origin (expected <category>/<port>)")
    }
}

impl Error for InvalidPortOrigin {}

fn valid_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 128
        && seg != "."
        && seg != ".."
        && !seg.starts_with('-')
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'.'))
}

/// Failure while invoking FreeBSD Ports (`make`) or `pkg`.
#[non_exhaustive]
#[derive(Debug)]
pub enum PortsError {
    /// Process startup or pipe error.
    Io(std::io::Error),
    /// Invalid or unsafe `quicksearch` query.
    InvalidQuery,
    /// `make` or `pkg` returned an unsuccessful exit status.
    CommandFailed {
        /// Exit status.
        status: ExitStatus,
        /// Captured stderr bytes.
        stderr: Vec<u8>,
    },
}

impl fmt::Display for PortsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "freebsd ports process: {err}"),
            Self::InvalidQuery => f.write_str("invalid or unsafe FreeBSD Ports search query"),
            Self::CommandFailed { status, stderr } => write!(
                f,
                "freebsd ports command exited with {status}: {}",
                String::from_utf8_lossy(stderr).trim_end()
            ),
        }
    }
}

impl Error for PortsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::InvalidQuery | Self::CommandFailed { .. } => None,
        }
    }
}

/// Explicit FreeBSD Ports (`make`) + `pkg info -ao` query backend.
#[derive(Clone, Debug)]
pub struct FreeBsdPorts {
    make_executable: PathBuf,
    pkg_executable: PathBuf,
    ports_dir: PathBuf,
    batch: bool,
}

impl Default for FreeBsdPorts {
    fn default() -> Self {
        Self::new()
    }
}

impl FreeBsdPorts {
    /// Uses `make`, `pkg`, and `/usr/ports`.
    pub fn new() -> Self {
        Self {
            make_executable: PathBuf::from("make"),
            pkg_executable: PathBuf::from("pkg"),
            ports_dir: PathBuf::from(DEFAULT_PORTS_DIR),
            batch: false,
        }
    }

    /// Overrides the ports tree directory (default `/usr/ports`).
    pub fn with_ports_dir(mut self, ports_dir: impl Into<PathBuf>) -> Self {
        self.ports_dir = ports_dir.into();
        self
    }

    /// Overrides the `make` and `pkg` executables (useful for fixtures/tests).
    pub fn with_executables(
        mut self,
        make_executable: impl Into<PathBuf>,
        pkg_executable: impl Into<PathBuf>,
    ) -> Self {
        self.make_executable = make_executable.into();
        self.pkg_executable = pkg_executable.into();
        self
    }

    /// Passes `BATCH=yes` to `make install` to accept default port build options non-interactively.
    pub fn with_batch(mut self, batch: bool) -> Self {
        self.batch = batch;
        self
    }

    /// Configured ports tree directory.
    pub fn ports_dir(&self) -> &Path {
        &self.ports_dir
    }

    /// Creates a native `make` [`Command`] for custom port targets.
    pub fn command(&self) -> Command {
        Command::new(&self.make_executable)
    }

    fn port_dir(&self, origin: &PortOrigin) -> Result<PathBuf, PortsError> {
        let ports_str = self.ports_dir.to_str().ok_or(PortsError::InvalidQuery)?;
        if ports_str.chars().any(|c| c == '\0' || c.is_control()) {
            return Err(PortsError::InvalidQuery);
        }
        let port_path = self.ports_dir.join(origin.category()).join(origin.port());
        if self.ports_dir.exists() && port_path.exists() {
            let canon_root = std::fs::canonicalize(&self.ports_dir).map_err(PortsError::Io)?;
            let canon_port = std::fs::canonicalize(&port_path).map_err(PortsError::Io)?;
            if !canon_port.starts_with(&canon_root) {
                return Err(PortsError::InvalidQuery);
            }
            return Ok(canon_port);
        }
        Ok(port_path)
    }

    /// Builds, installs, and cleans `origin` (`make -C <ports_dir>/<cat>/<port> [BATCH=yes] install clean`).
    pub fn install(&self, origin: &PortOrigin) -> Result<(), PortsError> {
        let port_path = self.port_dir(origin)?;
        let mut cmd = self.command().arg("-C").arg(port_path);
        if self.batch {
            cmd = cmd.arg("BATCH=yes");
        }
        cmd = bound_status(
            cmd.args(["install", "clean"])
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        );
        check(
            cmd.exec()
                .map_err(|err| PortsError::Io(exec_err_to_io(err)))?,
        )
    }

    /// Deinstalls `origin` (`make -C <ports_dir>/<cat>/<port> deinstall`).
    pub fn deinstall(&self, origin: &PortOrigin) -> Result<(), PortsError> {
        let port_path = self.port_dir(origin)?;
        let output = bound_status(
            self.command()
                .arg("-C")
                .arg(port_path)
                .arg("deinstall")
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| PortsError::Io(exec_err_to_io(err)))?;
        check(output)
    }

    /// Lists installed packages alongside their FreeBSD port origin (`pkg info -ao`).
    pub fn list_installed(&self) -> Result<Vec<Package>, PortsError> {
        let output = bound_capture(
            Command::new(&self.pkg_executable)
                .args(["info", "-ao"])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| PortsError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        Ok(parse_pkg_info_ao(&stdout))
    }

    /// Returns true if a package installed on this system matches `origin`.
    pub fn is_installed(&self, origin: &PortOrigin) -> Result<bool, PortsError> {
        let output = bound_capture(
            Command::new(&self.pkg_executable)
                .args(["info", "-ao", "--", origin.as_str()])
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| PortsError::Io(exec_err_to_io(err)))?;
        if output.status.code() == Some(70)
            || (!output.status.success() && output.stdout.is_empty() && output.stderr.is_empty())
        {
            return Ok(false);
        }
        let stdout = check_capture(output)?;
        Ok(parse_pkg_info_ao(&stdout).iter().any(|p| {
            p.metadata
                .get("origin")
                .is_some_and(|o| o == origin.as_str())
        }))
    }

    /// Searches the local ports index via `make -C <ports_dir> quicksearch key=<query>`.
    pub fn search(&self, query: &str) -> Result<Vec<Package>, PortsError> {
        validate_query(query)?;
        let ports_str = self.ports_dir.to_str().ok_or(PortsError::InvalidQuery)?;
        if ports_str.chars().any(|c| c == '\0' || c.is_control()) {
            return Err(PortsError::InvalidQuery);
        }
        let output = bound_capture(
            self.command()
                .arg("-C")
                .arg(&self.ports_dir)
                .arg("--")
                .arg("quicksearch")
                .arg(format!("key={query}"))
                .env("LC_ALL", "C")
                .stdin(Stdio::null()),
        )
        .output()
        .map_err(|err| PortsError::Io(exec_err_to_io(err)))?;
        let stdout = check_capture(output)?;
        Ok(parse_quicksearch(&stdout))
    }
}

fn validate_query(query: &str) -> Result<(), PortsError> {
    if query.is_empty()
        || query.len() > 128
        || query.starts_with('-')
        || !query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
    {
        return Err(PortsError::InvalidQuery);
    }
    Ok(())
}

fn split_name_version(pkg_ver: &str) -> (String, String) {
    match pkg_ver.rsplit_once('-') {
        Some((name, ver)) if !name.is_empty() && !ver.is_empty() => {
            (name.to_owned(), ver.to_owned())
        }
        _ => (pkg_ver.to_owned(), String::new()),
    }
}

fn parse_pkg_info_ao(stdout: &str) -> Vec<Package> {
    let mut pkgs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(pkg_ver) = cols.next() else {
            continue;
        };
        let origin = cols.next().unwrap_or("");
        let (name, version) = split_name_version(pkg_ver);
        let mut metadata = BTreeMap::new();
        if !origin.is_empty() {
            metadata.insert("origin".to_owned(), origin.to_owned());
        }
        pkgs.push(Package {
            name,
            version,
            metadata,
        });
    }
    pkgs
}

fn parse_quicksearch(stdout: &str) -> Vec<Package> {
    let mut pkgs = Vec::new();
    let mut current_port: Option<(String, String)> = None;
    let mut current_meta = BTreeMap::new();

    for line in stdout.lines().chain(std::iter::once("")) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if let Some((name, version)) = current_port.take() {
                pkgs.push(Package {
                    name,
                    version,
                    metadata: std::mem::take(&mut current_meta),
                });
            } else {
                current_meta.clear();
            }
            continue;
        }
        if let Some((key, val)) = trimmed.split_once(':') {
            let v = val.trim();
            match key.trim() {
                "Port" => current_port = Some(split_name_version(v)),
                "Path" => {
                    current_meta.insert("path".to_owned(), v.to_owned());
                }
                "Info" => {
                    current_meta.insert("description".to_owned(), v.to_owned());
                }
                _ => {}
            }
        }
    }
    pkgs
}

fn check(output: Output) -> Result<(), PortsError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(PortsError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn check_capture(output: Output) -> Result<String, PortsError> {
    if !output.status.success() {
        return Err(PortsError::CommandFailed {
            status: output.status,
            stderr: sanitize_stderr(&output.stderr),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| PortsError::CommandFailed {
        status: output.status,
        stderr: b"non-UTF-8 ports stdout".to_vec(),
    })
}
