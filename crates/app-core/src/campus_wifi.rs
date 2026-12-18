//! Foreground ScienceTokyo portal sign-in. The transport belongs to one Wi-Fi
//! connection and cookie jar; Core owns redirects, credentials and verification.
use crate::{
    error_code::{Coded, ErrorCode},
    school_auth::{SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentials},
};
use adpt_isct::login::{campus_wifi_form, campus_wifi_rejected};
use serde::Serialize;
use std::{future::Future, sync::Arc, time::Duration};
use url::Url;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
pub mod bound;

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
/// Published on https://www.noc.cii.isct.ac.jp/wireless/st-guide/, as is the
/// client range in `campus_network`.
pub const PASSPHRASE: &str = "STWireless";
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
    #[error("ScienceTokyo did not assign an address.")]
    NoAddress,
    #[error(transparent)]
    Credentials(#[from] SchoolAuthError),
    #[error("Could not load the campus Wi-Fi account.")]
    Worker,
}

impl Coded for WifiError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Network | Self::StillClosed | Self::NoAddress => ErrorCode::Network,
            Self::Page => ErrorCode::SchoolSiteChanged,
            Self::Credentials(error) => error.code(),
            Self::Worker => ErrorCode::Internal,
        }
    }
}

pub struct WifiReply {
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
    ) -> impl Future<Output = Result<WifiReply, WifiError>> + Send;
}

/// Where a request went, for the log: host and path only. The splash's query
/// names the device, and a form body carries the account.
pub fn place(url: &Url) -> String {
    format!("{}{}", url.host_str().unwrap_or_default(), url.path())
}

/// An error with the causes under it, as the log shows a failed request.
pub(crate) fn causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

async fn fetch(
    http: &(impl WifiHttp + ?Sized),
    mut url: Url,
    mut form: Option<String>,
) -> Result<(Url, WifiReply), WifiError> {
    for _ in 0..=10 {
        let was_post = form.is_some();
        let method = if was_post { "POST" } else { "GET" };
        let reply = match http.request(&url, form.take()).await {
            Ok(reply) => reply,
            Err(error) => {
                log::warn!("[campus-wifi] {method} {} failed: {error}", place(&url));
                return Err(error);
            }
        };
        log::info!("[campus-wifi] {method} {} -> {}", place(&url), reply.status);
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
            _ => return Ok((url, reply)),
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
    let (url, reply) = fetch(http, Url::parse(PROBE).map_err(|_| WifiError::Page)?, None).await?;
    if !(200..300).contains(&reply.status) {
        log::warn!(
            "[campus-wifi] the probe ended at {} with {}",
            place(&url),
            reply.status
        );
        return Err(WifiError::Network);
    }
    let body = reply.body;
    if is_splash(&url) {
        Ok(Some((url, body)))
    } else if url.as_str() == PROBE && body.contains("<TITLE>Success</TITLE>") {
        Ok(None)
    } else {
        log::warn!(
            "[campus-wifi] the probe ended at {}, neither the sign-in page nor the open internet",
            place(&url)
        );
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
    let Some(mut form) = campus_wifi_form(html, page, SSID) else {
        log::warn!("[campus-wifi] no sign-in form on {}", place(page));
        return Err(WifiError::Page);
    };
    let action = Url::parse(&form.action).map_err(|_| WifiError::Page)?;
    if !is_splash(&action) || action.origin() != page.origin() {
        log::warn!(
            "[campus-wifi] the form sends to {}, off the sign-in page",
            place(&action)
        );
        return Err(WifiError::Page);
    }
    form.set("email", &credentials.username);
    form.set("password", &credentials.password);
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form.fields())
        .finish();
    Ok((action, body))
}

/// Read the saved account once per tap, before any network change or request.
pub async fn saved_account(
    auth: Arc<SchoolAuthService>,
) -> Result<Option<SchoolCredentials>, WifiError> {
    Ok(
        tokio::task::spawn_blocking(move || auth.load(SchoolAuthProfile::TokyoTech))
            .await
            .map_err(|_| WifiError::Worker)??,
    )
}

pub async fn sign_in(
    http: &(impl WifiHttp + ?Sized),
    credentials: &SchoolCredentials,
    step: impl Fn(Step),
) -> Result<Outcome, WifiError> {
    step(Step::OpeningPortal);
    let Some((page, html)) = probe(http).await? else {
        log::info!("[campus-wifi] already online");
        return Ok(Outcome::AlreadyOnline);
    };
    step(Step::SigningIn);
    let (action, form) = login_form(&page, &html, credentials)?;
    // A grant can take effect before the redirect finishes. Never repeat a POST.
    if let Ok((url, reply)) = fetch(http, action, Some(form)).await {
        if is_splash(&url)
            && (matches!(reply.status, 401 | 403) || campus_wifi_rejected(&reply.body))
        {
            log::warn!("[campus-wifi] the sign-in page refused the account");
            return Ok(Outcome::Rejected);
        }
    }
    step(Step::Verifying);
    for _ in 0..6 {
        if matches!(online(http).await, Ok(true)) {
            log::info!("[campus-wifi] signed in");
            return Ok(Outcome::SignedIn);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    log::warn!("[campus-wifi] still closed 6 s after signing in");
    Err(WifiError::StillClosed)
}
