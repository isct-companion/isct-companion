//! Foreground ScienceTokyo sign-in, one per tap or click. Core decides every
//! step: which network the device is on, whether to join, the portal's
//! redirects, form and verification. Each platform supplies `WifiPorts`: what
//! the Wi-Fi is on, how to join, and HTTP bound to that one connection.
use crate::session::auth::{
    SchoolAuthError, SchoolAuthProfile, SchoolAuthService, SchoolCredentials,
};
use crate::pages::login::{campus_wifi_form, campus_wifi_rejected};
use serde::Serialize;
use std::{future::Future, net::Ipv4Addr, sync::Arc, time::Duration};
use url::Url;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
pub mod bound;

/// Addresses from one physical Wi-Fi interface, excluding VPN and cellular.
#[derive(Clone, Copy)]
pub enum Network {
    Portal(Ipv4Addr),
    ScienceTokyoX,
    Other,
}

impl Network {
    pub fn from_addresses(addresses: impl IntoIterator<Item = std::net::IpAddr>) -> Self {
        let mut network = Self::Other;
        for ip in addresses {
            if let std::net::IpAddr::V4(address) = ip {
                if app_rules::school::network::is_science_tokyo_address(ip) {
                    return Self::Portal(address);
                }
            }
            if app_rules::school::network::is_science_tokyo_x_address(ip) {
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

/// How one tap ended. Shells show the copy for it.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CampusWifiOutcome {
    SignedIn,
    /// The network was already open; nothing was submitted.
    AlreadyOnline,
    NeedsAccount,
    Rejected,
    /// On ScienceTokyoX and leaving it was not asked for; nothing changed.
    ScienceTokyoX,
    /// ScienceTokyo is kept among the person's networks, but the device did
    /// not move onto it in time; a tap once it has signs in.
    Saved,
}

impl CampusWifiOutcome {
    /// The key of the outcome's copy in the shared locale catalogs.
    pub fn copy_key(self) -> &'static str {
        match self {
            Self::SignedIn => "tools.campusWifi.signedInToScienceTokyo",
            Self::AlreadyOnline => "tools.campusWifi.alreadyConnected",
            Self::NeedsAccount => "tools.campusWifi.saveTheTokyoTechPortal",
            Self::Rejected => "tools.campusWifi.thePortalRefusedTheTokyo",
            Self::ScienceTokyoX => "tools.campusWifi.scienceTokyoXNoSignIn",
            Self::Saved => "tools.campusWifi.savedTapOnceConnected",
        }
    }
}

/// Sign-in stages, in order, reported as they start. A stage that is not
/// needed (already on ScienceTokyo) is skipped.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    Joining,
    OpeningPortal,
    SigningIn,
    Verifying,
}

impl Step {
    /// The key of the stage's copy in the shared locale catalogs.
    pub fn copy_key(self) -> &'static str {
        match self {
            Self::Joining => "tools.campusWifi.joiningScienceTokyo",
            Self::OpeningPortal => "tools.campusWifi.openingTheSignInPage",
            Self::SigningIn => "common.signingIn",
            Self::Verifying => "tools.campusWifi.waitingForTheNetworkTo",
        }
    }
}

/// Mapped to codes in `error_code`.
#[derive(Debug, thiserror::Error)]
pub enum WifiError {
    #[error("no Wi-Fi interface")]
    NoInterface,
    #[error("could not join ScienceTokyo: {0}")]
    Join(String),
    #[error("ScienceTokyo did not assign an address")]
    NoAddress,
    #[error("could not reach the campus Wi-Fi portal: {0}")]
    Network(String),
    #[error("the ScienceTokyo sign-in page has changed: {0}")]
    Page(String),
    #[error("the portal answered but the network is still closed")]
    StillClosed,
    #[error("a campus Wi-Fi sign-in is already running")]
    Busy,
    #[error("campus Wi-Fi is not in the demo")]
    Demo,
    #[error(transparent)]
    Credentials(#[from] SchoolAuthError),
    #[error("{0}")]
    System(String),
    /// A platform port's own failure, with the code it chose.
    #[error(transparent)]
    Platform(app_rules::error::CoreFailure),
}

impl app_rules::error::Coded for WifiError {
    fn code(&self) -> app_rules::error::ErrorCode {
        use app_rules::error::ErrorCode as C;
        match self {
            Self::NoInterface => C::WifiMissing,
            Self::Join(_) | Self::NoAddress => C::WifiJoinFailed,
            Self::Network(_) => C::Network,
            Self::Page(_) => C::SchoolSiteChanged,
            Self::StillClosed => C::WifiStillClosed,
            Self::Busy => C::Busy,
            Self::Demo => C::Unavailable,
            Self::Credentials(error) => error.code(),
            Self::System(_) => C::Internal,
            Self::Platform(failure) => failure.code,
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

/// How the platform brought the device toward ScienceTokyo. A person who
/// declines the system's prompt ends the tap with `ErrorCode::Cancelled`.
pub enum Joined {
    /// On ScienceTokyo, with this leased address.
    Address(Ipv4Addr),
    /// The network is kept, but the device has not moved onto it yet.
    Saved,
}

/// What tells a waiting join that the Wi-Fi's addresses may have changed.
pub trait AddressChanges {
    fn next(&mut self) -> impl Future<Output = Result<(), WifiError>> + Send;
}

/// Waits for the Wi-Fi's ScienceTokyo lease after a join: reads `addresses`,
/// and again after each change, for up to 30 s. `None` when it never came.
pub async fn lease(
    addresses: impl Fn() -> Vec<std::net::IpAddr>,
    changes: &mut impl AddressChanges,
) -> Result<Option<Ipv4Addr>, WifiError> {
    let lease = async {
        loop {
            if let Network::Portal(address) = Network::from_addresses(addresses()) {
                return Ok(address);
            }
            changes.next().await?;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), lease)
        .await
        .ok()
        .transpose()
}

/// The platform half of one sign-in.
pub trait WifiPorts: Sync {
    type Http: WifiHttp + Send;
    /// The network the Wi-Fi is on now.
    fn network(&self) -> Network;
    /// Brings the device onto ScienceTokyo from another network or none.
    fn join(&self) -> impl Future<Output = Result<Joined, WifiError>> + Send;
    /// HTTP over the Wi-Fi, from its ScienceTokyo `address`.
    fn http(&self, address: Ipv4Addr) -> Result<Self::Http, WifiError>;
}

/// One tap: the saved account, then the network, joining when needed, then
/// the portal. Leaving ScienceTokyoX needs `leave_science_tokyo_x`, so the
/// person can confirm it first.
pub async fn connect(
    ports: &impl WifiPorts,
    auth: Arc<SchoolAuthService>,
    leave_science_tokyo_x: bool,
    step: impl Fn(Step) + Sync,
) -> Result<CampusWifiOutcome, WifiError> {
    if cfg!(feature = "demo") {
        return Err(WifiError::Demo);
    }
    static SIGN_IN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _busy = SIGN_IN.try_lock().map_err(|_| WifiError::Busy)?;
    // Read once per tap, before any network change or request.
    let Some(credentials) = saved_account(auth).await? else {
        return Ok(CampusWifiOutcome::NeedsAccount);
    };
    let network = ports.network();
    log::info!(
        "[campus-wifi] on {}",
        match network {
            Network::Portal(_) => "ScienceTokyo",
            Network::ScienceTokyoX => "ScienceTokyoX",
            Network::Other => "neither campus network",
        }
    );
    let address = match network {
        Network::Portal(address) => address,
        Network::ScienceTokyoX if !leave_science_tokyo_x => {
            return Ok(CampusWifiOutcome::ScienceTokyoX)
        }
        _ => {
            step(Step::Joining);
            match ports.join().await? {
                Joined::Address(address) => address,
                Joined::Saved => return Ok(CampusWifiOutcome::Saved),
            }
        }
    };
    sign_in(&ports.http(address)?, &credentials, step).await
}

/// Where a request went, for the log: host and path only. The splash's query
/// names the device, and a form body carries the account.
fn place(url: &Url) -> String {
    format!("{}{}", url.host_str().unwrap_or_default(), url.path())
}

async fn fetch(
    http: &(impl WifiHttp + ?Sized),
    mut url: Url,
    mut form: Option<String>,
) -> Result<(Url, WifiReply), WifiError> {
    for _ in 0..=10 {
        let was_post = form.is_some();
        let method = if was_post { "POST" } else { "GET" };
        let reply = http
            .request(&url, form.take())
            .await
            .map_err(|error| match error {
                WifiError::Network(cause) => {
                    WifiError::Network(format!("{method} {}: {cause}", place(&url)))
                }
                other => other,
            })?;
        log::info!("[campus-wifi] {method} {} -> {}", place(&url), reply.status);
        match reply.status {
            301 | 302 | 303 | 307 | 308 => {
                // A body-preserving redirect must never replay the account.
                if was_post && matches!(reply.status, 307 | 308) {
                    return Err(WifiError::Page(format!(
                        "{} would resend the account",
                        reply.status
                    )));
                }
                let location = reply
                    .location
                    .as_deref()
                    .ok_or_else(|| WifiError::Page("a redirect without a Location".into()))?;
                url = url
                    .join(location)
                    .map_err(|_| WifiError::Page("an unreadable redirect".into()))?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(WifiError::Page(format!("a redirect to {}:", url.scheme())));
                }
            }
            _ => return Ok((url, reply)),
        }
    }
    Err(WifiError::Page("more than 10 redirects".into()))
}

/// Meraki's hosted splash pages.
fn is_splash(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| host.ends_with(".network-auth.com"))
        && url.path().starts_with("/splash/")
}

/// `None` when online, otherwise the splash page the network redirects to,
/// with its HTML.
async fn probe(http: &(impl WifiHttp + ?Sized)) -> Result<Option<(Url, String)>, WifiError> {
    let start = Url::parse(PROBE).map_err(|error| WifiError::System(error.to_string()))?;
    let (url, reply) = fetch(http, start, None).await?;
    if !(200..300).contains(&reply.status) {
        return Err(WifiError::Network(format!(
            "the probe ended at {} with {}",
            place(&url),
            reply.status
        )));
    }
    let body = reply.body;
    if is_splash(&url) {
        Ok(Some((url, body)))
    } else if url.as_str() == PROBE && body.contains("<TITLE>Success</TITLE>") {
        Ok(None)
    } else {
        Err(WifiError::Page(format!(
            "the probe ended at {}, neither the sign-in page nor the open internet",
            place(&url)
        )))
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
    // Meraki serves one template to every network; only the title names
    // ScienceTokyo, and it gates where the portal password may go.
    let mut form = campus_wifi_form(html, page, SSID)
        .ok_or_else(|| WifiError::Page(format!("no sign-in form on {}", place(page))))?;
    let action = Url::parse(&form.action)
        .map_err(|_| WifiError::Page("an unreadable form action".into()))?;
    if !is_splash(&action) || action.origin() != page.origin() {
        return Err(WifiError::Page(format!(
            "the form sends to {}, off the sign-in page",
            place(&action)
        )));
    }
    form.set("email", &credentials.username);
    form.set("password", &credentials.password);
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form.fields())
        .finish();
    Ok((action, body))
}

async fn saved_account(
    auth: Arc<SchoolAuthService>,
) -> Result<Option<SchoolCredentials>, WifiError> {
    Ok(
        tokio::task::spawn_blocking(move || auth.load(SchoolAuthProfile::TokyoTech))
            .await
            .map_err(|error| WifiError::System(error.to_string()))??,
    )
}

async fn sign_in(
    http: &(impl WifiHttp + ?Sized),
    credentials: &SchoolCredentials,
    step: impl Fn(Step),
) -> Result<CampusWifiOutcome, WifiError> {
    step(Step::OpeningPortal);
    let Some((page, html)) = probe(http).await? else {
        log::info!("[campus-wifi] already online");
        return Ok(CampusWifiOutcome::AlreadyOnline);
    };
    step(Step::SigningIn);
    let (action, form) = login_form(&page, &html, credentials)?;
    // A grant can take effect before the redirect finishes, so a failure here
    // is left to the probes below. Never repeat a POST.
    if let Ok((url, reply)) = fetch(http, action, Some(form)).await {
        // A refused login returns to the splash with its error box shown.
        if is_splash(&url)
            && (matches!(reply.status, 401 | 403) || campus_wifi_rejected(&reply.body))
        {
            log::info!("[campus-wifi] the sign-in page refused the account");
            return Ok(CampusWifiOutcome::Rejected);
        }
    }
    // The access point applies the grant a moment after the portal answers;
    // errors meanwhile are transient.
    step(Step::Verifying);
    for _ in 0..6 {
        if matches!(online(http).await, Ok(true)) {
            log::info!("[campus-wifi] signed in");
            return Ok(CampusWifiOutcome::SignedIn);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(WifiError::StillClosed)
}
