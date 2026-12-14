//! Explicit process-based pacman operations.
use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};

use neotales_exec::Command;
use neotales_ospm_core::{ActionOptions, Install, PackageName, Remove};

use crate::{bound_status, exec_err_to_io, sanitize_stderr, validate_cli_flags};

/// Failure invoking pacman.
#[derive(Debug)]
#[non_exhaustive]
pub enum PacmanError {
    /// Process startup or output error.
    Io(std::io::Error),
    /// Pacman returned an unsuccessful status.
    Exit {
        /// Process exit status.
        status: ExitStatus,
        /// Captured standard error.
        stderr: Vec<u8>,
    },
}
impl fmt::Display for PacmanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "pacman: {e}"),
            Self::Exit { status, stderr } => write!(
                f,
                "pacman exited with {status}: {}",
                String::from_utf8_lossy(stderr)
            ),
        }
    }
}
impl Error for PacmanError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Exit { .. } => None,
        }
    }
}

/// Explicit pacman CLI backend. It never invokes sudo.
#[derive(Debug, Clone)]
pub struct Pacman {
    executable: PathBuf,
}
impl Default for Pacman {
    fn default() -> Self {
        Self::new()
    }
}
impl Pacman {
    /// Use pacman from PATH.
    pub fn new() -> Self {
        Self::with_executable("pacman")
    }
    /// Use a specific executable.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
        }
    }
    /// Build a native command to customize arguments and output handling.
    pub fn command(&self) -> Command {
        Command::new(&self.executable)
    }
    fn run(
        &self,
        action: &str,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), PacmanError> {
        if !validate_cli_flags(&options.flags)
            || options.version.is_some()
            || !options.extra.is_empty()
        {
            return Err(PacmanError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "unsupported or unsafe pacman option",
            )));
        }
        let output = bound_status(
            self.command()
                .arg(action)
                .args(&options.flags)
                .args(["--", package.as_str()])
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::piped()),
        )
        .exec()
        .map_err(|err| PacmanError::Io(exec_err_to_io(err)))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(PacmanError::Exit {
                status: output.status,
                stderr: sanitize_stderr(&output.stderr),
            })
        }
    }
}
impl Install for Pacman {
    type Error = PacmanError;
    fn install_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run("-S", package, options)
    }
}
impl Remove for Pacman {
    type Error = PacmanError;
    fn remove_with_options(
        &self,
        package: &PackageName,
        options: &ActionOptions,
    ) -> Result<(), Self::Error> {
        self.run("-R", package, options)
    }
}
