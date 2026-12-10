//! Releases on GitHub: the list, and the download of a release's files.
//!
//! The token goes to the API host only. A file is fetched from its API address with
//! `Accept: application/octet-stream`; GitHub answers with a redirect to a signed address on
//! another host, and the agent never carries `Authorization` across a redirect.

use std::fmt;
use std::io::{Read, Write};
use std::time::Duration;

use serde::Deserialize;

use crate::token::Token;

/// GitHub's API.
pub const API: &str = "https://api.github.com";
/// Releases per page asked for, and the most pages read (GitHub's maximum page size).
const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 50;
/// The release list of one page is never larger than this.
const MAX_LIST_BYTES: u64 = 16 << 20;
/// How long each step may wait: resolving, connecting, the answer's headers, and every single
/// read. A transfer that keeps moving can take as long as it needs; one that stalls fails. (A
/// limit on the whole call would make a large file on a slow line fail forever.)
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// A file of a release, as the API lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    /// The API address of the file: fetched with the token.
    pub url: String,
    /// The public address of the file. Used without a token, so that a public release does not
    /// spend the API's small hourly allowance on every file.
    #[serde(default)]
    pub browser_download_url: Option<String>,
    pub size: u64,
}

/// A release, as the API lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// Why a fetch failed. The token never appears in it.
#[derive(Debug)]
pub enum FetchError {
    /// The server answered, with an error status.
    Status { status: u16, url: String },
    /// No answer: network, TLS, DNS.
    Network(String),
    /// More bytes than allowed.
    TooLarge { limit: u64 },
    /// The answer is not what GitHub sends.
    Json(String),
    /// Writing the downloaded bytes failed.
    Write(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Status { status: 401, url } | FetchError::Status { status: 403, url } => {
                write!(
                    f,
                    "GitHub refused {url}: the token is missing, expired or has no access"
                )
            }
            FetchError::Status { status: 404, url } => {
                write!(
                    f,
                    "GitHub has no {url} (a private repository needs a token)"
                )
            }
            FetchError::Status { status, url } => write!(f, "GitHub answered {status} for {url}"),
            FetchError::Network(e) => write!(f, "network: {e}"),
            FetchError::TooLarge { limit } => write!(f, "more than the expected {limit} bytes"),
            FetchError::Json(e) => write!(f, "unexpected answer from GitHub: {e}"),
            FetchError::Write(e) => write!(f, "saving the download: {e}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Releases of one repository.
pub struct GitHub {
    agent: ureq::Agent,
    api: String,
    repo: String,
    token: Option<Token>,
}

impl GitHub {
    /// `repo` is `owner/name`.
    pub fn new(repo: &str, token: Option<Token>) -> Self {
        Self::with_api(API, repo, token)
    }

    /// Against another API address: a GitHub Enterprise server, or a test server.
    pub fn with_api(api: &str, repo: &str, token: Option<Token>) -> Self {
        // TLS is rustls with aws-lc-rs (post-quantum key exchange), as ureq's `rustls` gives it.
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
            .user_agent(format!("hata-updater/{}", crate::VERSION))
            .timeout_resolve(Some(STEP_TIMEOUT))
            .timeout_connect(Some(STEP_TIMEOUT))
            .timeout_recv_response(Some(STEP_TIMEOUT))
            .timeout_per_read(Some(STEP_TIMEOUT))
            .build();
        GitHub {
            agent: config.into(),
            api: api.trim_end_matches('/').to_owned(),
            repo: repo.to_owned(),
            token,
        }
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    fn redact(&self, text: String) -> String {
        match &self.token {
            Some(token) => token.redact(&text),
            None => text,
        }
    }

    fn get(&self, url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, FetchError> {
        let mut request = self
            .agent
            .get(url)
            .header("Accept", accept)
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {}", token.secret()));
        }
        let response = request
            .call()
            .map_err(|e| FetchError::Network(self.redact(e.to_string())))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(FetchError::Status {
                status,
                url: url.to_owned(),
            });
        }
        Ok(response)
    }

    /// Every release, drafts excluded, pre-releases included, newest first as GitHub lists them.
    pub fn releases(&self) -> Result<Vec<Release>, FetchError> {
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!(
                "{}/repos/{}/releases?per_page={PER_PAGE}&page={page}",
                self.api, self.repo
            );
            let mut response = self.get(&url, "application/vnd.github+json")?;
            let text = response
                .body_mut()
                .with_config()
                .limit(MAX_LIST_BYTES)
                .read_to_string()
                .map_err(|e| FetchError::Network(self.redact(e.to_string())))?;
            let releases: Vec<Release> =
                serde_json::from_str(&text).map_err(|e| FetchError::Json(e.to_string()))?;
            let last = releases.len() < PER_PAGE;
            all.extend(releases.into_iter().filter(|r| !r.draft));
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// Copy a release file into `sink`, refusing more than `limit` bytes. Returns the count.
    pub fn download(
        &self,
        asset: &Asset,
        limit: u64,
        sink: &mut dyn Write,
    ) -> Result<u64, FetchError> {
        // With a token: the API address (a private repository needs it; the token stays on the
        // API host). Without one: the public address, which costs nothing of the API allowance.
        let url = match (&self.token, &asset.browser_download_url) {
            (None, Some(public)) => public.as_str(),
            _ => asset.url.as_str(),
        };
        let mut response = self.get(url, "application/octet-stream")?;
        // One byte over the limit is enough to know the file is too large.
        let mut reader = response.body_mut().with_config().limit(limit + 1).reader();
        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                // ureq reports its own body limit as an error; it means one byte too many.
                Err(_) if total >= limit => return Err(FetchError::TooLarge { limit }),
                Err(e) => return Err(FetchError::Network(self.redact(e.to_string()))),
            };
            total += n as u64;
            if total > limit {
                return Err(FetchError::TooLarge { limit });
            }
            sink.write_all(&buffer[..n])
                .map_err(|e| FetchError::Write(e.to_string()))?;
        }
        Ok(total)
    }

    /// A small file read whole, such as a manifest.
    pub fn fetch_text(&self, asset: &Asset, limit: u64) -> Result<String, FetchError> {
        let mut bytes = Vec::new();
        self.download(asset, limit, &mut bytes)?;
        String::from_utf8(bytes).map_err(|e| FetchError::Json(e.to_string()))
    }
}
