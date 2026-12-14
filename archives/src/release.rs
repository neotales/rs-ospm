//! Deterministic selection of platform-specific release assets.
use std::collections::BTreeMap;
use std::fmt;

/// A release asset supplied by a hosting provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Asset {
    /// Asset name as reported by the provider.
    pub name: String,
    /// Download URL as reported by the provider.
    pub url: String,
}

/// Linux C-library ABI classification used to distinguish glibc and musl hosts.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinuxLibc {
    /// GNU C Library (`glibc`).
    Glibc,
    /// musl libc (Alpine / static-friendly Linux).
    Musl,
    /// Non-Linux host or undetermined Linux libc.
    Unknown,
}

impl LinuxLibc {
    /// Canonical Rust/target-triple suffix (`"gnu"` or `"musl"`), if known.
    #[must_use]
    pub const fn env_suffix(self) -> Option<&'static str> {
        match self {
            Self::Glibc => Some("gnu"),
            Self::Musl => Some("musl"),
            Self::Unknown => None,
        }
    }
}

/// Inspects dynamic linker paths to determine whether a Linux host runs musl or glibc.
#[must_use]
pub fn detect_linux_libc_from_paths(paths: &[&str]) -> LinuxLibc {
    let mut saw_glibc = false;
    for path in paths {
        if path.contains("ld-musl-") {
            return LinuxLibc::Musl;
        }
        if path.contains("ld-linux") || path.contains("ld64.so") {
            saw_glibc = true;
        }
    }
    if saw_glibc {
        LinuxLibc::Glibc
    } else {
        LinuxLibc::Unknown
    }
}

/// Platform values used for selection and templates.
///
/// Construct values with [`Target::new`] so additional target fields can be
/// added without breaking callers.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    /// Operating-system identifier, such as `linux`, `macos`, or `windows`.
    pub os: String,
    /// Architecture identifier, such as `x86_64` or `aarch64`.
    pub arch: String,
}
impl Target {
    /// Creates a target from operating-system and architecture identifiers.
    pub fn new(os: impl Into<String>, arch: impl Into<String>) -> Self {
        Self {
            os: os.into(),
            arch: arch.into(),
        }
    }

    /// The platform for which this program was compiled.
    pub fn current() -> Self {
        Self::new(std::env::consts::OS, std::env::consts::ARCH)
    }

    /// Probes the runtime Linux libc ABI (`musl` vs `glibc`), returning [`LinuxLibc::Unknown`] off Linux.
    #[must_use]
    pub fn host_libc(&self) -> LinuxLibc {
        if self.os != "linux" {
            return LinuxLibc::Unknown;
        }
        if cfg!(target_env = "musl") {
            return LinuxLibc::Musl;
        }
        let candidates = [
            "/lib/ld-musl-x86_64.so.1",
            "/lib/ld-musl-aarch64.so.1",
            "/lib64/ld-linux-x86-64.so.2",
            "/lib/ld-linux-aarch64.so.1",
            "/lib/x86_64-linux-gnu/libc.so.6",
        ];
        let existing: Vec<&str> = candidates
            .iter()
            .copied()
            .filter(|p| std::path::Path::new(p).exists())
            .collect();
        let detected = detect_linux_libc_from_paths(&existing);
        if detected != LinuxLibc::Unknown {
            return detected;
        }
        if cfg!(target_env = "gnu") {
            LinuxLibc::Glibc
        } else {
            LinuxLibc::Unknown
        }
    }

    /// Returns a best-effort Rust/LLVM target triple hint for this target.
    #[must_use]
    pub fn target_triple_hint(&self) -> String {
        match self.os.as_str() {
            "linux" => {
                let env = self.host_libc().env_suffix().unwrap_or("gnu");
                format!("{}-unknown-linux-{env}", self.arch)
            }
            "macos" => format!("{}-apple-darwin", self.arch),
            "windows" => format!("{}-pc-windows-msvc", self.arch),
            other => format!("{}-unknown-{other}", self.arch),
        }
    }
}

/// Maximum rendered asset name length in bytes.
const MAX_RENDERED_ASSET_BYTES: usize = 16 * 1024;

/// Explicit selection template and provider-specific value mappings.
///
/// Construct values with [`AssetOptions::new`] or [`AssetOptions::default`]
/// and the `with_*` builder methods.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetOptions {
    /// Exact asset name template using `{os}`, `{arch}`, and `{version}`.
    /// If absent, conservative platform and architecture inference is used.
    pub template: Option<String>,
    /// Pre-rendered literal asset name to match verbatim without placeholder expansion.
    pub exact_name: Option<String>,
    /// Per-target templates keyed by `os/arch`, taking precedence over `template`.
    pub target_templates: BTreeMap<String, String>,
    /// Map canonical OS identifiers to names used in a template.
    pub os_mapping: BTreeMap<String, String>,
    /// Map canonical architecture identifiers to names used in a template.
    pub arch_mapping: BTreeMap<String, String>,
}

impl AssetOptions {
    /// Creates empty asset options that use automatic platform inference.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the exact asset name template using `{os}`, `{arch}`, and `{version}`.
    pub fn with_template(mut self, template: impl Into<String>) -> Self {
        self.template = Some(template.into());
        self
    }

    /// Sets a pre-rendered literal asset name matched verbatim.
    pub fn with_exact_name(mut self, exact_name: impl Into<String>) -> Self {
        self.exact_name = Some(exact_name.into());
        self
    }

    /// Inserts a per-target template keyed by `os/arch`.
    pub fn with_target_template(
        mut self,
        target_key: impl Into<String>,
        template: impl Into<String>,
    ) -> Self {
        self.target_templates
            .insert(target_key.into(), template.into());
        self
    }

    /// Inserts a canonical-OS to template-OS mapping.
    pub fn with_os_mapping(
        mut self,
        canonical: impl Into<String>,
        rendered: impl Into<String>,
    ) -> Self {
        self.os_mapping.insert(canonical.into(), rendered.into());
        self
    }

    /// Inserts a canonical-architecture to template-architecture mapping.
    pub fn with_arch_mapping(
        mut self,
        canonical: impl Into<String>,
        rendered: impl Into<String>,
    ) -> Self {
        self.arch_mapping.insert(canonical.into(), rendered.into());
        self
    }
}

/// Failure to resolve exactly one asset.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SelectionError {
    /// The template contains an unknown or malformed placeholder.
    InvalidTemplate,
    /// The platform or architecture is unsupported for inference.
    UnsupportedTarget,
    /// No asset matched.
    NoMatch,
    /// More than one asset matched.
    Ambiguous,
}
impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidTemplate => "invalid asset template",
            Self::UnsupportedTarget => "unsupported platform for asset inference",
            Self::NoMatch => "no matching release asset",
            Self::Ambiguous => "multiple matching release assets",
        })
    }
}
impl std::error::Error for SelectionError {}

/// Alias for the release asset selection error type.
pub type ReleaseError = SelectionError;

fn render(
    template: &str,
    target: &Target,
    version: &str,
    options: &AssetOptions,
) -> Result<String, SelectionError> {
    let os = options.os_mapping.get(&target.os).unwrap_or(&target.os);
    let arch = options
        .arch_mapping
        .get(&target.arch)
        .unwrap_or(&target.arch);
    let mut output = String::with_capacity(template.len().min(MAX_RENDERED_ASSET_BYTES));
    let mut rest = template;
    while let Some(index) = rest.find('{') {
        let prefix = &rest[..index];
        if prefix.contains('}') {
            return Err(SelectionError::InvalidTemplate);
        }
        if output.len().saturating_add(prefix.len()) > MAX_RENDERED_ASSET_BYTES {
            return Err(SelectionError::InvalidTemplate);
        }
        output.push_str(prefix);
        let tail = &rest[index + 1..];
        let end = tail.find('}').ok_or(SelectionError::InvalidTemplate)?;
        let replacement = match &tail[..end] {
            "os" => os,
            "arch" => arch,
            "version" => version,
            _ => return Err(SelectionError::InvalidTemplate),
        };
        if output.len().saturating_add(replacement.len()) > MAX_RENDERED_ASSET_BYTES {
            return Err(SelectionError::InvalidTemplate);
        }
        output.push_str(replacement);
        rest = &tail[end + 1..];
    }
    if rest.contains('}') || output.len().saturating_add(rest.len()) > MAX_RENDERED_ASSET_BYTES {
        return Err(SelectionError::InvalidTemplate);
    }
    output.push_str(rest);
    Ok(output)
}

fn contains_token(name: &str, token: &str) -> bool {
    name.match_indices(token).any(|(start, _)| {
        let before = name[..start].chars().next_back();
        let after = name[start + token.len()..].chars().next();
        before.is_none_or(|c| !c.is_ascii_alphanumeric())
            && after.is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

fn has_supported_archive_extension(name: &str) -> bool {
    const SUFFIXES: &[&str] = &[
        ".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2",
    ];
    let bytes = name.as_bytes();
    SUFFIXES.iter().any(|ext| {
        let suffix = ext.as_bytes();
        bytes.len() >= suffix.len()
            && bytes[bytes.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    })
}

fn select_index<'a, I>(
    names: I,
    target: &Target,
    version: &str,
    options: &AssetOptions,
) -> Result<usize, SelectionError>
where
    I: IntoIterator<Item = &'a str>,
{
    let exact = match &options.exact_name {
        Some(exact) => Some(exact.clone()),
        None => {
            let target_key = format!("{}/{}", target.os, target.arch);
            options
                .target_templates
                .get(&target_key)
                .or(options.template.as_ref())
                .map(String::as_str)
                .map(|t| render(t, target, version, options))
                .transpose()?
        }
    };
    let mut matched_idx = None;
    if let Some(exact) = exact {
        for (idx, name) in names.into_iter().enumerate() {
            if name == exact {
                if matched_idx.is_some() {
                    return Err(SelectionError::Ambiguous);
                }
                matched_idx = Some(idx);
            }
        }
    } else {
        let os: &[&str] = match target.os.as_str() {
            "linux" => &["linux"],
            "windows" => &["windows", "win"],
            "macos" => &["darwin", "macos", "osx"],
            _ => return Err(SelectionError::UnsupportedTarget),
        };
        let arch: &[&str] = match target.arch.as_str() {
            "x86_64" => &["x86_64", "amd64", "x64"],
            "aarch64" => &["aarch64", "arm64"],
            "x86" => &["386", "i386", "i686", "x86"],
            "arm" => &["arm", "armv7", "armv7l"],
            _ => return Err(SelectionError::UnsupportedTarget),
        };
        for (idx, raw_name) in names.into_iter().enumerate() {
            if !has_supported_archive_extension(raw_name) {
                continue;
            }
            let name = raw_name.to_ascii_lowercase();
            let is_match = os.iter().any(|token| contains_token(&name, token))
                && arch.iter().any(|token| contains_token(&name, token))
                && !(target.arch == "x86"
                    && (contains_token(&name, "x86_64") || contains_token(&name, "x86-64")));
            if is_match {
                if matched_idx.is_some() {
                    return Err(SelectionError::Ambiguous);
                }
                matched_idx = Some(idx);
            }
        }
    }
    matched_idx.ok_or(SelectionError::NoMatch)
}

#[cfg(any(feature = "github", feature = "gitlab"))]
pub(crate) fn select_asset_index<'a, I>(
    names: I,
    target: &Target,
    version: &str,
    options: &AssetOptions,
) -> Result<usize, SelectionError>
where
    I: IntoIterator<Item = &'a str>,
{
    select_index(names, target, version, options)
}

/// Select one asset, rejecting ambiguous results rather than guessing.
///
/// Templates match the whole asset name. Automatic matching accepts supported
/// archive extensions and requires explicit OS and architecture tokens.
pub fn select_asset<'a>(
    assets: &'a [Asset],
    target: &Target,
    version: &str,
    options: &AssetOptions,
) -> Result<&'a Asset, SelectionError> {
    let index = select_index(
        assets.iter().map(|a| a.name.as_str()),
        target,
        version,
        options,
    )?;
    Ok(&assets[index])
}

#[cfg(test)]
mod libc_tests {
    use super::*;

    #[test]
    fn detects_musl_and_glibc_from_loader_paths() {
        assert_eq!(
            detect_linux_libc_from_paths(&["/lib/ld-musl-x86_64.so.1"]),
            LinuxLibc::Musl
        );
        assert_eq!(
            detect_linux_libc_from_paths(&["/lib64/ld-linux-x86-64.so.2"]),
            LinuxLibc::Glibc
        );
        assert_eq!(detect_linux_libc_from_paths(&[]), LinuxLibc::Unknown);
    }

    #[test]
    fn unicode_asset_names_never_panic_and_match_by_suffix() {
        for name in ["ééa", "tool-日本語", "app-é", "🦀"] {
            assert!(!has_supported_archive_extension(name), "{name:?}");
        }
        assert!(has_supported_archive_extension(
            "tool-日本語-linux-x86_64.tar.gz"
        ));
        assert!(has_supported_archive_extension("app-é-v1.ZIP"));
    }

    #[test]
    fn selection_engine_matches_exact_and_inferred_unicode_names() {
        let assets = [
            Asset {
                name: "tool-日本語-linux-x86_64.tar.gz".into(),
                url: "https://example.org/a.tar.gz".into(),
            },
            Asset {
                name: "app-é-v1.zip".into(),
                url: "https://example.org/b.zip".into(),
            },
        ];
        let linux = Target::new("linux", "x86_64");
        assert_eq!(
            select_asset(&assets, &linux, "v1", &AssetOptions::new())
                .unwrap()
                .name,
            "tool-日本語-linux-x86_64.tar.gz"
        );
        let macos = Target::new("macos", "aarch64");
        let exact = AssetOptions::new().with_exact_name("app-é-v1.zip");
        assert_eq!(
            select_asset(&assets, &macos, "v1", &exact).unwrap().name,
            "app-é-v1.zip"
        );
        assert_eq!(
            select_index(
                assets.iter().map(|a| a.name.as_str()),
                &linux,
                "v1",
                &AssetOptions::new()
            ),
            Ok(0)
        );
        assert_eq!(
            select_index(assets.iter().map(|a| a.name.as_str()), &macos, "v1", &exact),
            Ok(1)
        );
    }

    #[test]
    fn target_triple_hint_formats_standard_platforms() {
        let mac = Target::new("macos", "aarch64");
        assert_eq!(mac.target_triple_hint(), "aarch64-apple-darwin");
        let win = Target::new("windows", "x86_64");
        assert_eq!(win.target_triple_hint(), "x86_64-pc-windows-msvc");
    }
}
