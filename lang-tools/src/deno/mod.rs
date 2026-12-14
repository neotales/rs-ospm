//! Explicit process backend for Deno global tools and project dependencies.
//!
//! [`Deno`] invokes an injected `deno` executable directly, without a shell.
//! Global executable installation and project dependency operations are
//! separate methods because a launcher in the installation bin directory is
//! not a dependency recorded in a project manifest.

use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use neotales_exec::{Command, Output, OutputStream};

mod spec;

pub use spec::{
    DependencySection, ExecutableName, GlobalTool, InvalidExecutableName, InvalidPackage,
    InvalidPackageName, InvalidScript, PackageName, Registry, RegistryPackage, ScriptSource,
};

use crate::{CLI_TIMEOUT, exec_err_to_io, sanitize_stderr, validate_cli_flags_os};

const MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;

/// A Deno executable invoked as an external process.
///
/// The default executable is `deno`, which the platform resolves from `PATH`
/// (`deno.exe` on Windows). The process inherits the caller's environment, so
/// `DENO_DIR`, `DENO_INSTALL_ROOT`, registry authentication, proxy settings and
/// the module cache keep their usual meaning.
#[derive(Clone, Debug)]
pub struct Deno {
    executable: PathBuf,
    install_root: Option<PathBuf>,
    working_directory: Option<PathBuf>,
    project_directory: Option<PathBuf>,
    allow_all: bool,
}

impl Default for Deno {
    fn default() -> Self {
        Self::new()
    }
}

impl Deno {
    /// Uses `deno` from the current process's `PATH`.
    pub fn new() -> Self {
        Self::with_executable("deno")
    }

    /// Uses an explicit executable, useful for a configured installation or a test fixture.
    pub fn with_executable(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            install_root: None,
            working_directory: None,
            project_directory: None,
            allow_all: false,
        }
    }

    /// Sets the working directory for every command.
    pub fn with_working_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.working_directory = Some(directory.into());
        self
    }

    /// Sets the installation root for global operations.
    pub fn with_install_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.install_root = Some(root.into());
        self
    }

    /// Sets the working directory for project operations.
    pub fn with_project_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.project_directory = Some(directory.into());
        self
    }

    /// Grants every runtime permission to globally installed tools (`--allow-all`).
    pub fn allow_all(mut self, allow: bool) -> Self {
        self.allow_all = allow;
        self
    }

    /// The configured executable; a relative path is resolved when spawned.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// The configured installation root, or `None` for Deno's default.
    pub fn install_root(&self) -> Option<&Path> {
        self.install_root.as_deref()
    }

    /// The configured working directory for all commands, or `None` for the process default.
    pub fn working_directory(&self) -> Option<&Path> {
        self.working_directory.as_deref()
    }

    /// The configured project directory, or `None` for the process default.
    pub fn project_directory(&self) -> Option<&Path> {
        self.project_directory.as_deref()
    }

    /// Whether global installs may pass `--allow-all`.
    pub fn allows_all_permissions(&self) -> bool {
        self.allow_all
    }

    /// Creates a native `deno` command for operations this backend does not wrap.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.executable);
        if let Some(directory) = &self.working_directory {
            command = command.current_dir(directory);
        }
        command
    }

    /// Creates a native `deno` command in the configured project directory.
    pub fn project_command(&self) -> Command {
        let mut command = self.command();
        if let Some(directory) = &self.project_directory {
            let effective = match &self.working_directory {
                Some(base) if directory.is_relative() => base.join(directory),
                _ => directory.clone(),
            };
            command = command.current_dir(effective);
        }
        command
    }

    /// Creates the `deno install --global` command for a tool.
    pub fn install_command(&self, tool: &GlobalTool) -> Result<Command, DenoError> {
        self.global_install_command(tool, false, std::iter::empty::<&OsStr>())
    }

    /// Creates the `deno install --global --force` command for a tool.
    pub fn replace_command(&self, tool: &GlobalTool) -> Result<Command, DenoError> {
        self.global_install_command(tool, true, std::iter::empty::<&OsStr>())
    }

    fn global_install_command<I, S>(
        &self,
        tool: &GlobalTool,
        force: bool,
        flags: I,
    ) -> Result<Command, DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags)
            .map_err(|msg| DenoError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg)))?;
        let command = self.command().args(["install", "--global"]);
        let mut command = self.with_install_root_arg(command)?;
        command = command.arg("--name").arg(tool.name().as_str());
        if force {
            command = command.arg("--force");
        }
        if self.allow_all {
            command = command.arg("--allow-all");
        }
        Ok(command.args(&flags).arg("--").arg(tool.argument()))
    }

    /// Creates the `deno uninstall --global` command for an executable name.
    pub fn uninstall_command(&self, name: &ExecutableName) -> Result<Command, DenoError> {
        self.uninstall_command_with_flags(name, std::iter::empty::<&OsStr>())
    }

    fn uninstall_command_with_flags<I, S>(
        &self,
        name: &ExecutableName,
        flags: I,
    ) -> Result<Command, DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags)
            .map_err(|msg| DenoError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg)))?;
        let command = self.with_install_root_arg(self.command().args(["uninstall", "--global"]))?;
        Ok(command.args(&flags).arg("--").arg(name.as_str()))
    }

    /// Creates the `deno add` command for a project dependency.
    pub fn add_command(&self, package: &RegistryPackage, section: DependencySection) -> Command {
        self.add_command_with_flags(package, section, std::iter::empty::<&OsStr>())
    }

    fn add_command_with_flags<I, S>(
        &self,
        package: &RegistryPackage,
        section: DependencySection,
        flags: I,
    ) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = self.project_command().arg("add");
        if let Some(flag) = section.flag() {
            command = command.arg(flag);
        }
        command
            .arg("--save-exact")
            .args(flags)
            .arg("--")
            .arg(package.specifier())
    }

    /// Creates the `deno remove` command for a project dependency.
    pub fn remove_command(&self, name: &PackageName) -> Command {
        self.remove_command_with_flags(name, std::iter::empty::<&OsStr>())
    }

    fn remove_command_with_flags<I, S>(&self, name: &PackageName, flags: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.project_command()
            .arg("remove")
            .args(flags)
            .arg("--")
            .arg(name.as_str())
    }

    /// Creates the `deno install` command for the configured project.
    pub fn install_project_command(&self) -> Command {
        self.project_command().arg("install")
    }

    /// Returns the installation bin directory used by global operations.
    pub fn bin_directory(&self) -> Result<PathBuf, DenoError> {
        let root = self.resolve_root()?;
        Ok(if root.ends_with("bin") {
            root
        } else {
            root.join("bin")
        })
    }

    /// Returns the launcher path for an executable name.
    pub fn launcher_path(&self, name: &ExecutableName) -> Result<PathBuf, DenoError> {
        Ok(launcher_path(&self.bin_directory()?, name))
    }

    /// Checks the installation bin directory for a launcher.
    pub fn is_global_installed(&self, name: &ExecutableName) -> Result<bool, DenoError> {
        let bin = self.bin_directory()?;
        match fs::metadata(&bin) {
            Ok(metadata) if !metadata.is_dir() => {
                return Err(DenoError::InstallRootInvalid(bin));
            }
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                if error.kind() == io::ErrorKind::NotADirectory {
                    return Err(DenoError::InstallRootInvalid(bin));
                }
                return Ok(false);
            }
            Err(error) => return Err(DenoError::Io(error)),
        }
        match fs::metadata(launcher_path(&bin, name)) {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(DenoError::Io(error)),
        }
    }

    /// Installs a global tool without overwriting an existing launcher.
    pub fn install_global(&self, tool: &GlobalTool) -> Result<InstalledExecutable, DenoError> {
        self.install_global_inner(tool, false, std::iter::empty::<&OsStr>())
    }

    /// Installs a global tool without overwriting an existing launcher, with extra CLI flags.
    pub fn install_global_with_flags<I, S>(
        &self,
        tool: &GlobalTool,
        flags: I,
    ) -> Result<InstalledExecutable, DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.install_global_inner(tool, false, flags)
    }

    /// Installs a global tool and overwrites an existing installation.
    pub fn replace_global(&self, tool: &GlobalTool) -> Result<InstalledExecutable, DenoError> {
        self.install_global_inner(tool, true, std::iter::empty::<&OsStr>())
    }

    /// Installs a global tool and overwrites an existing installation, with extra CLI flags.
    pub fn replace_global_with_flags<I, S>(
        &self,
        tool: &GlobalTool,
        flags: I,
    ) -> Result<InstalledExecutable, DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.install_global_inner(tool, true, flags)
    }

    fn install_global_inner<I, S>(
        &self,
        tool: &GlobalTool,
        force: bool,
        flags: I,
    ) -> Result<InstalledExecutable, DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let launcher = self.launcher_path(tool.name())?;
        if !force && self.is_global_installed(tool.name())? {
            return Err(DenoError::AlreadyInstalled {
                name: tool.name().clone(),
                launcher,
            });
        }
        let command = self.global_install_command(tool, force, flags)?;
        run_status(command)?;
        match fs::metadata(&launcher) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(DenoError::MissingLauncher {
                    name: tool.name().clone(),
                    launcher,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(DenoError::MissingLauncher {
                    name: tool.name().clone(),
                    launcher,
                });
            }
            Err(error) => return Err(DenoError::Io(error)),
        }
        Ok(InstalledExecutable {
            name: tool.name().clone(),
            requested_version: tool.version().map(str::to_owned),
            launcher,
        })
    }

    /// Removes a global tool.
    pub fn uninstall_global(&self, name: &ExecutableName) -> Result<(), DenoError> {
        run_status(self.uninstall_command(name)?)
    }

    /// Removes a global tool with extra CLI flags.
    pub fn uninstall_global_with_flags<I, S>(
        &self,
        name: &ExecutableName,
        flags: I,
    ) -> Result<(), DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        run_status(self.uninstall_command_with_flags(name, flags)?)
    }

    /// Adds a project dependency at an exact version.
    pub fn add_project(
        &self,
        package: &RegistryPackage,
        section: DependencySection,
    ) -> Result<(), DenoError> {
        run_status(self.add_command(package, section))
    }

    /// Adds a project dependency at an exact version with extra CLI flags.
    pub fn add_project_with_flags<I, S>(
        &self,
        package: &RegistryPackage,
        section: DependencySection,
        flags: I,
    ) -> Result<(), DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags)
            .map_err(|msg| DenoError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg)))?;
        run_status(self.add_command_with_flags(package, section, &flags))
    }

    /// Removes a project dependency.
    pub fn remove_project(&self, name: &PackageName) -> Result<(), DenoError> {
        run_status(self.remove_command(name))
    }

    /// Removes a project dependency with extra CLI flags.
    pub fn remove_project_with_flags<I, S>(
        &self,
        name: &PackageName,
        flags: I,
    ) -> Result<(), DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags)
            .map_err(|msg| DenoError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg)))?;
        run_status(self.remove_command_with_flags(name, &flags))
    }

    /// Installs the configured project's dependencies.
    pub fn install_project(&self) -> Result<(), DenoError> {
        run_status(self.install_project_command())
    }

    /// Installs the configured project's dependencies with extra CLI flags.
    pub fn install_project_with_flags<I, S>(&self, flags: I) -> Result<(), DenoError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let flags: Vec<std::ffi::OsString> = flags
            .into_iter()
            .map(|s| s.as_ref().to_os_string())
            .collect();
        validate_cli_flags_os(&flags)
            .map_err(|msg| DenoError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg)))?;
        run_status(self.install_project_command().args(&flags))
    }

    fn with_install_root_arg(&self, command: Command) -> Result<Command, DenoError> {
        if let Some(root) = &self.install_root {
            if root.as_os_str().is_empty() {
                return Err(DenoError::InstallRootInvalid(root.clone()));
            }
            Ok(command.arg("--root").arg(root))
        } else {
            Ok(command)
        }
    }

    fn resolve_root(&self) -> Result<PathBuf, DenoError> {
        let root = if let Some(root) = &self.install_root {
            if root.as_os_str().is_empty() {
                return Err(DenoError::InstallRootInvalid(root.clone()));
            }
            root.clone()
        } else if let Some(root) = env::var_os("DENO_INSTALL_ROOT")
            && !root.is_empty()
        {
            PathBuf::from(root)
        } else {
            let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
            let home = env::var_os(key).ok_or(DenoError::HomeNotSet)?;
            PathBuf::from(home).join(".deno")
        };
        Ok(match &self.working_directory {
            Some(base) if !root.is_absolute() => base.join(root),
            _ => root,
        })
    }
}

fn launcher_path(bin: &Path, name: &ExecutableName) -> PathBuf {
    launcher_path_for(bin, name, cfg!(windows))
}

fn launcher_path_for(bin: &Path, name: &ExecutableName, windows: bool) -> PathBuf {
    let path = bin.join(name.as_str());
    if windows {
        path.with_extension("cmd")
    } else {
        path
    }
}

fn run_status(command: Command) -> Result<(), DenoError> {
    let output = run_captured(command)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(DenoError::Exit {
            status: output.status,
            stdout: output.stdout,
            stderr: sanitize_stderr(&output.stderr),
        })
    }
}

fn run_captured(command: Command) -> Result<Output, DenoError> {
    command
        .stdin(Stdio::null())
        .max_output_bytes(MAX_STREAM_BYTES)
        .fail_on_output_limit(true)
        .timeout(CLI_TIMEOUT)
        .output()
        .map_err(|error| match error {
            neotales_exec::Error::OutputTooLarge { stream, limit, .. } => {
                DenoError::OutputTooLarge {
                    stream: match stream {
                        OutputStream::Stdout => "stdout",
                        OutputStream::Stderr => "stderr",
                    },
                    limit,
                }
            }
            other => DenoError::Io(exec_err_to_io(other)),
        })
}

/// A global tool that this provider installed successfully.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledExecutable {
    /// The validated executable name.
    pub name: ExecutableName,
    /// The exact version that was requested, or `None` for a script.
    pub requested_version: Option<String>,
    /// The launcher path the provider verified after the install.
    pub launcher: PathBuf,
}

/// Failure invoking Deno or inspecting an installation.
#[non_exhaustive]
#[derive(Debug)]
pub enum DenoError {
    /// The process could not be started or its output could not be read.
    Io(io::Error),
    /// Deno returned an unsuccessful exit status.
    Exit {
        /// The process exit status.
        status: ExitStatus,
        /// Captured standard output.
        stdout: Vec<u8>,
        /// Captured standard error. Deno writes progress, success and error messages here.
        stderr: Vec<u8>,
    },
    /// A stream exceeded the capture limit, so the child was killed.
    OutputTooLarge {
        /// `stdout` or `stderr`.
        stream: &'static str,
        /// The per-stream limit in bytes.
        limit: usize,
    },
    /// The installation root is empty, or the computed bin path is not a directory.
    InstallRootInvalid(PathBuf),
    /// No home directory was available to compute Deno's default root.
    HomeNotSet,
    /// The launcher already exists and `--force` was not requested.
    AlreadyInstalled {
        /// The executable name.
        name: ExecutableName,
        /// The existing launcher.
        launcher: PathBuf,
    },
    /// Deno reported success but the expected launcher is absent or is not a file.
    MissingLauncher {
        /// The executable name.
        name: ExecutableName,
        /// The launcher path that was checked.
        launcher: PathBuf,
    },
}

impl fmt::Display for DenoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "deno process: {error}"),
            Self::Exit { status, stderr, .. } => {
                let stderr = String::from_utf8_lossy(stderr);
                if stderr.trim().is_empty() {
                    write!(f, "deno exited with {status}")
                } else {
                    write!(f, "deno exited with {status}: {}", stderr.trim_end())
                }
            }
            Self::OutputTooLarge { stream, limit } => {
                write!(f, "deno {stream} exceeded the {limit}-byte capture limit")
            }
            Self::InstallRootInvalid(path) => {
                write!(f, "deno installation root is not usable: {}", path.display())
            }
            Self::HomeNotSet => f.write_str(
                "HOME on Unix or USERPROFILE on Windows is not set, so Deno's default installation root cannot be computed",
            ),
            Self::AlreadyInstalled { name, launcher } => write!(
                f,
                "deno executable `{name}` is already installed at {}; use replace_global to overwrite it",
                launcher.display()
            ),
            Self::MissingLauncher { name, launcher } => write!(
                f,
                "deno reported success but the launcher for `{name}` is missing at {}",
                launcher.display()
            ),
        }
    }
}

impl Error for DenoError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Exit { .. }
            | Self::OutputTooLarge { .. }
            | Self::InstallRootInvalid(_)
            | Self::HomeNotSet
            | Self::AlreadyInstalled { .. }
            | Self::MissingLauncher { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{ExecutableName, launcher_path_for};

    #[test]
    fn launcher_extension_follows_the_platform() {
        let name = ExecutableName::new("example-tool").unwrap();
        assert_eq!(
            launcher_path_for(Path::new("bin"), &name, false),
            Path::new("bin/example-tool")
        );
        assert_eq!(
            launcher_path_for(Path::new("bin"), &name, true),
            Path::new("bin/example-tool.cmd")
        );
    }
}
