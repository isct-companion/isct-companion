//! Foreground ScienceTokyo portal sign-in. The transport belongs to one Wi-Fi
//! connection and cookie jar; Core owns redirects, credentials and verification.
use crate::{
    error_code::{Coded, ErrorCode},
    school_auth::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentials},
};
use scraper::{Html, Selector};
use serde::Serialize;
use std::{future::Future, sync::Arc, time::Duration};
use url::Url;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod apple;

/// Addresses from one physical Wi-Fi interface, excluding VPN and cellular.
#[derive(Clone, Copy)]
pub enum Network {
    Portal(std::net::Ipv4Addr),
    ScienceTokyoX,
    Other,
}

impl Network {
    pub fn from_addresses(addresses: impl IntoIterator<Item = std::net::IpAddr>) -> Self {
        let mut network = Self::Other;
        for ip in addresses {
            if let std::net::IpAddr::V4(address) = ip {
                if crate::campus_network::is_science_tokyo_address(ip) {
                    return Self::Portal(address);
                }
            }
            if crate::campus_network::is_science_tokyo_x_address(ip) {
                network = Self::ScienceTokyoX;
            }
        }
        network
    }
}

pub const SSID: &str = "ScienceTokyo";
const PROBE: &str = "http://captive.apple.com/hotspot-detect.html";

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    SignedIn,
    AlreadyOnline,
    NeedsAccount,
    Rejected,
    ScienceTokyoX,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    Joining,
    OpeningPortal,
    SigningIn,
    Verifying,
}

#[derive(Debug, thiserror::Error)]
pub enum WifiError {
    #[error("Could not reach the campus Wi-Fi portal.")]
    Network,
    #[error("The ScienceTokyo sign-in page has changed.")]
    Page,
    #[error("The portal answered but the network is still closed.")]
    StillClosed,
    #[error(transparent)]
    Credentials(#[from] SchoolAuthError),
    #[error("Could not load the campus Wi-Fi account.")]
    Worker,
}

impl Coded for WifiError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Network | Self::StillClosed => ErrorCode::Network,
            Self::Page => ErrorCode::SchoolSiteChanged,
            Self::Credentials(error) => error.code(),
            Self::Worker => ErrorCode::Internal,
        }
    }
}

pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
}

/// One HTTP request, without following redirects. Only Core can send a POST.
pub trait WifiHttp: Sync {
    fn request(
        &self,
        url: &Url,
        form: Option<String>,
    ) -> impl Future<Output = Result<Response, WifiError>> + Send;
}

async fn fetch(
    http: &(impl WifiHttp + ?Sized),
    mut url: Url,
    mut form: Option<String>,
) -> Result<(Url, String), WifiError> {
    for _ in 0..=10 {
        let was_post = form.is_some();
        let reply = http.request(&url, form.take()).await?;
        match reply.status {
            301 | 302 | 303 | 307 | 308 => {
                // A body-preserving redirect must never replay the account.
                if was_post && matches!(reply.status, 307 | 308) {
                    return Err(WifiError::Page);
                }
                url = url
                    .join(reply.location.as_deref().ok_or(WifiError::Page)?)
                    .map_err(|_| WifiError::Page)?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(WifiError::Page);
                }
            }
            200..=299 => return Ok((url, reply.body)),
            _ => return Err(WifiError::Network),
        }
    }
    Err(WifiError::Page)
}

fn is_splash(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| host.ends_with(".network-auth.com"))
        && url.path().starts_with("/splash/")
}

async fn probe(http: &(impl WifiHttp + ?Sized)) -> Result<Option<(Url, String)>, WifiError> {
    let (url, body) = fetch(http, Url::parse(PROBE).map_err(|_| WifiError::Page)?, None).await?;
    if is_splash(&url) {
        Ok(Some((url, body)))
    } else if url.as_str() == PROBE && body.contains("<TITLE>Success</TITLE>") {
        Ok(None)
    } else {
        Err(WifiError::Page)
    }
}

pub async fn online(http: &(impl WifiHttp + ?Sized)) -> Result<bool, WifiError> {
    Ok(probe(http).await?.is_none())
}

fn login_form(
    page: &Url,
    html: &str,
    credentials: &SchoolCredentials,
) -> Result<(Url, String), WifiError> {
    let (action, mut fields) = {
        let document = Html::parse_document(html);
        let select = |css: &str| Selector::parse(css).map_err(|_| WifiError::Page);
        // Meraki serves one template to every network; only the title names
        // ScienceTokyo, and it gates where the portal password may go.
        let title: String = document
            .select(&select("title")?)
            .flat_map(|title| title.text())
            .collect();
        let email = select("input[name=email]")?;
        let password = select("input[name=password]")?;
        let form = document
            .select(&select("form#sign_in_form[method=post]")?)
            .next()
            .filter(|form| {
                title.contains(SSID)
                    && form.select(&email).next().is_some()
                    && form.select(&password).next().is_some()
            })
            .ok_or(WifiError::Page)?;
        let action = form
            .value()
            .attr("action")
            .and_then(|action| page.join(action).ok())
            .filter(|action| is_splash(action) && action.origin() == page.origin())
            .ok_or(WifiError::Page)?;
        let hidden: Vec<(String, String)> = form
            .select(&select("input[type=hidden][name]")?)
            .map(|input| {
                let value = input.value();
                let field = |name| value.attr(name).unwrap_or_default().to_string();
                (field("name"), field("value"))
            })
            .collect();
        (action, hidden)
    };
    fields.push(("email".into(), credentials.username.clone()));
    fields.push(("password".into(), credentials.password.clone()));
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    Ok((action, body))
}

pub async fn sign_in(
    http: &(impl WifiHttp + ?Sized),
    auth: Arc<SchoolAuthService>,
    step: impl Fn(Step),
) -> Result<Outcome, WifiError> {
    step(Step::OpeningPortal);
    let Some((page, html)) = probe(http).await? else {
        return Ok(Outcome::AlreadyOnline);
    };
    step(Step::SigningIn);
    let credentials = tokio::task::spawn_blocking(move || auth.load(SchoolAuthProfile::TokyoTech))
        .await
        .map_err(|_| WifiError::Worker)??;
    let Some(credentials) = credentials else {
        return Ok(Outcome::NeedsAccount);
    };
    let (action, form) = login_form(&page, &html, &credentials)?;
    // A grant can take effect before the redirect finishes. Never repeat a POST.
    if let Ok((url, html)) = fetch(http, action, Some(form)).await {
        let error = Selector::parse(".login-error").map_err(|_| WifiError::Page)?;
        if is_splash(&url)
            && Html::parse_document(&html)
                .select(&error)
                .any(|node| !node.value().classes().any(|class| class == "hidden"))
        {
            return Ok(Outcome::Rejected);
        }
    }
    step(Step::Verifying);
    for _ in 0..6 {
        if matches!(online(http).await, Ok(true)) {
            return Ok(Outcome::SignedIn);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(WifiError::StillClosed)
}
