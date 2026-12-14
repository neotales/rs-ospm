//! GitHub release discovery and verified asset installation.
use std::fmt;
use std::io;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::archive::{
    InstallError, InstallOptions, PinnedResolver, install_https, validate_https_url,
};
use crate::release::{AssetOptions, SelectionError, Target, select_asset_index};
use serde::Deserialize;

/// Maximum JSON response size accepted from the GitHub API (8 MiB).
const MAX_API_JSON_BYTES: u64 = 8 * 1024 * 1024;

/// A release and its downloadable assets.
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    /// Release tag.
    pub tag_name: String,
    /// Uploaded release assets.
    pub assets: Vec<ReleaseAsset>,
}

/// A GitHub release asset.
#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseAsset {
    /// Asset filename.
    pub name: String,
    /// HTTPS asset download URL.
    pub browser_download_url: String,
    /// Provider-reported digest, when supplied; it is not independently trusted.
    pub digest: Option<String>,
}

/// Failure discovering, selecting, or installing a release.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// Invalid endpoint or repository input supplied by the caller.
    Invalid(&'static str),
    /// GitHub API request transport failed.
    Http(reqwest::Error),
    /// Reading the GitHub API response body failed.
    Io(io::Error),
    /// The API response exceeded the 8 MiB limit.
    ResponseTooLarge,
    /// The API response was not valid release JSON.
    Json(serde_json::Error),
    /// The API answered with a non-success HTTP status.
    ///
    /// A redirect status appears here when the client refused to follow it,
    /// either because it would leave HTTPS or because the redirect limit was
    /// reached.
    Status(reqwest::StatusCode),
    /// No unique asset could be selected.
    Selection(SelectionError),
    /// The download or installation failed.
    Install(InstallError),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "GitHub provider: {e}"),
            Self::Http(e) => write!(f, "GitHub API: {e}"),
            Self::Io(e) => write!(f, "GitHub API response: {e}"),
            Self::ResponseTooLarge => f.write_str("GitHub API response exceeded 8 MiB limit"),
            Self::Json(e) => write!(f, "invalid GitHub release JSON: {e}"),
            Self::Status(s) => write!(f, "GitHub API returned HTTP {s}"),
            Self::Selection(e) => write!(f, "GitHub release asset: {e}"),
            Self::Install(e) => write!(f, "GitHub release installation: {e}"),
        }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(e) => Some(e),
            Self::Io(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Selection(e) => Some(e),
            Self::Install(e) => Some(e),
            Self::Invalid(_) | Self::ResponseTooLarge | Self::Status(_) => None,
        }
    }
}

/// Alias for the GitHub provider error type.
pub type GitHubError = Error;

/// Reject values that the URL segment encoder would silently drop.
///
/// `Url::path_segments_mut` omits `.` and `..` segments, so accepting them
/// would request a different endpoint than the caller named.
fn validate_segment(value: &str, message: &'static str) -> Result<(), Error> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.chars().any(char::is_control)
        || value.contains(['\\', '?'])
        || value
            .split(['/', '\\'])
            .any(|part| part == "." || part == "..")
    {
        return Err(Error::Invalid(message));
    }
    Ok(())
}

/// Maximum number of redirects followed before returning the redirect.
const MAX_REDIRECTS: usize = 10;

/// Follow a redirect only while it stays on HTTPS and within the limit.
///
/// `previous` counts the initial request plus every redirect already
/// followed, matching `reqwest::redirect::Attempt::previous`.
fn should_follow_redirect(previous: usize, next_scheme: &str) -> bool {
    next_scheme == "https" && previous <= MAX_REDIRECTS
}

/// Convert a non-success API status into an error.
fn ensure_success(status: reqwest::StatusCode) -> Result<(), Error> {
    if status.is_success() {
        Ok(())
    } else {
        Err(Error::Status(status))
    }
}

/// Blocking GitHub release client.
///
/// Requests use anonymous, unauthenticated API access and are therefore subject
/// to GitHub's public rate limits; a rate-limit response surfaces as
/// [`Error::Status`]. No authentication token configuration is provided.
#[derive(Clone, Debug)]
pub struct Github {
    api: reqwest::Url,
    client: reqwest::blocking::Client,
}
impl Github {
    /// Create a client for the public GitHub API.
    pub fn new() -> Result<Self, Error> {
        Self::with_api_base("https://api.github.com/")
    }

    /// Configure an HTTPS API base, such as a GitHub Enterprise API endpoint.
    pub fn with_api_base(api: &str) -> Result<Self, Error> {
        let api = reqwest::Url::parse(api).map_err(|_| Error::Invalid("invalid API URL"))?;
        if !validate_https_url(&api, false) || api.query().is_some() || api.fragment().is_some() {
            return Err(Error::Invalid(
                "API URL must be an HTTPS base without credentials, query, fragment, or private addresses",
            ));
        }
        let client = reqwest::blocking::Client::builder()
            .user_agent("neotales-ospm-github")
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .dns_resolver(Arc::new(PinnedResolver::new(false)))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if should_follow_redirect(attempt.previous().len(), attempt.url().scheme())
                    && validate_https_url(attempt.url(), false)
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|e| Error::Http(e.without_url()))?;
        Ok(Self { api, client })
    }

    /// Fetch the latest published release, or a release for an exact tag.
    pub fn release(
        &self,
        owner: &str,
        repository: &str,
        tag: Option<&str>,
    ) -> Result<Release, Error> {
        let url = self.endpoint(owner, repository, tag)?;
        let response = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .map_err(|e| Error::Http(e.without_url()))?;
        ensure_success(response.status())?;
        if response
            .content_length()
            .is_some_and(|len| len > MAX_API_JSON_BYTES)
        {
            return Err(Error::ResponseTooLarge);
        }
        let mut buf = Vec::new();
        response
            .take(MAX_API_JSON_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(Error::Io)?;
        if buf.len() as u64 > MAX_API_JSON_BYTES {
            return Err(Error::ResponseTooLarge);
        }
        serde_json::from_slice(&buf).map_err(Error::Json)
    }

    /// Build the API URL for a repository release.
    ///
    /// Each caller-supplied value becomes exactly one percent-encoded path
    /// segment, so a tag containing `/`, `#`, `%`, or a space cannot alter the
    /// endpoint. `.` and `..` are rejected rather than dropped by the
    /// encoder.
    fn endpoint(
        &self,
        owner: &str,
        repository: &str,
        tag: Option<&str>,
    ) -> Result<reqwest::Url, Error> {
        validate_segment(owner, "owner must not be empty, '.', or '..'")?;
        validate_segment(repository, "repository must not be empty, '.', or '..'")?;
        if let Some(tag) = tag {
            validate_segment(tag, "tag must not be empty, '.', or '..'")?;
        }
        let mut url = self.api.clone();
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|_| Error::Invalid("API URL cannot be a base"))?;
            path.pop_if_empty()
                .extend(["repos", owner, repository, "releases"]);
            match tag {
                Some(tag) => {
                    path.extend(["tags", tag]);
                }
                None => {
                    path.push("latest");
                }
            }
        }
        Ok(url)
    }
}

impl Release {
    /// Select an asset using the release tag as the template version.
    pub fn select(&self, target: &Target, options: &AssetOptions) -> Result<&ReleaseAsset, Error> {
        let index = select_asset_index(
            self.assets.iter().map(|a| a.name.as_str()),
            target,
            &self.tag_name,
            options,
        )
        .map_err(Error::Selection)?;
        Ok(&self.assets[index])
    }

    /// Select, download, verify, and install an asset using a trusted SHA-256.
    ///
    /// `install.sha256` must come from a trusted source. The provider-reported
    /// digest is informational and is not automatically treated as trusted.
    pub fn install(
        &self,
        target: &Target,
        selection: &AssetOptions,
        install: &InstallOptions,
    ) -> Result<PathBuf, Error> {
        let asset = self.select(target, selection)?;
        install_https(&asset.browser_download_url, install).map_err(Error::Install)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(base: &str) -> Github {
        Github::with_api_base(base).expect("valid test API base")
    }

    // The URL cannot be observed through the public API without a TLS server,
    // so endpoint construction is asserted directly here.
    #[test]
    fn latest_endpoint_is_appended_to_base_with_or_without_trailing_slash() {
        for base in ["https://api.github.com", "https://api.github.com/"] {
            let url = client(base).endpoint("owner", "repo", None).unwrap();
            assert_eq!(
                url.as_str(),
                "https://api.github.com/repos/owner/repo/releases/latest"
            );
        }
    }

    #[test]
    fn enterprise_base_keeps_its_path_prefix() {
        let url = client("https://ghe.example/api/v3/")
            .endpoint("owner", "repo", Some("v1.0.0"))
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://ghe.example/api/v3/repos/owner/repo/releases/tags/v1.0.0"
        );
    }

    #[test]
    fn caller_values_become_single_percent_encoded_segments() {
        let url = client("https://api.github.com/")
            .endpoint("weird owner", "repo/name", Some("release/v1 #1"))
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://api.github.com/repos/weird%20owner/repo%2Fname/releases/tags/release%2Fv1%20%231"
        );
    }

    #[test]
    fn percent_in_caller_value_is_encoded_once() {
        let url = client("https://api.github.com/")
            .endpoint("owner", "repo", Some("v1%2F"))
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://api.github.com/repos/owner/repo/releases/tags/v1%252F"
        );
    }

    #[test]
    fn dot_segments_are_rejected_instead_of_being_dropped() {
        let client = client("https://api.github.com/");
        let cases = [
            ("", "repo", None),
            ("owner", "", None),
            ("owner", "repo", Some("")),
            (".", "repo", None),
            ("..", "repo", None),
            ("owner", ".", None),
            ("owner", "..", None),
            ("owner", "repo", Some(".")),
            ("owner", "repo", Some("..")),
        ];
        for (owner, repository, tag) in cases {
            assert!(
                matches!(
                    client.endpoint(owner, repository, tag),
                    Err(Error::Invalid(_))
                ),
                "accepted owner={owner:?} repository={repository:?} tag={tag:?}"
            );
        }
    }

    #[test]
    fn non_success_statuses_are_status_errors_not_input_errors() {
        for status in [
            reqwest::StatusCode::FOUND,
            reqwest::StatusCode::UNAUTHORIZED,
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::NOT_FOUND,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            reqwest::StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            match ensure_success(status) {
                Err(Error::Status(actual)) => assert_eq!(actual, status),
                other => panic!("expected a status error for {status}, got {other:?}"),
            }
        }
        assert!(ensure_success(reqwest::StatusCode::OK).is_ok());
        assert_eq!(
            ensure_success(reqwest::StatusCode::NOT_FOUND)
                .unwrap_err()
                .to_string(),
            "GitHub API returned HTTP 404 Not Found"
        );
    }

    #[test]
    fn redirects_must_stay_on_https_and_stop_at_the_limit() {
        for previous in 0..=MAX_REDIRECTS {
            assert!(should_follow_redirect(previous, "https"));
        }
        assert!(!should_follow_redirect(MAX_REDIRECTS + 1, "https"));
        for scheme in ["http", "ftp", "file", ""] {
            assert!(!should_follow_redirect(0, scheme), "followed {scheme}");
        }
    }

    #[test]
    fn selection_errors_expose_a_source() {
        let error = Error::Selection(SelectionError::Ambiguous);
        assert!(std::error::Error::source(&error).is_some());
    }
}

#[test]
fn response_decode_errors_are_distinct_from_caller_input() {
    let json = serde_json::from_str::<Release>("not json").unwrap_err();
    let error = Error::Json(json);
    assert!(std::error::Error::source(&error).is_some());
    let io = Error::Io(std::io::Error::other("read failed"));
    assert!(std::error::Error::source(&io).is_some());
    let too_large = Error::ResponseTooLarge;
    assert!(std::error::Error::source(&too_large).is_none());
    assert!(matches!(Error::Invalid("input"), Error::Invalid(_)));
}
