//! Configure the school's hosts and request budgets, leaving transport to app-infra.

pub mod cookies;
pub(crate) use crate::school::{kyomu, moodle};

use app_infra::http;
#[allow(unused_imports)] // Old path until the layer cutover.
pub(crate) use app_infra::http::redact;
pub(crate) use app_infra::http::{classify, host_failing, Limits, USER_AGENT};
pub use app_infra::http::{client_builder, Body, BoxFuture};
pub type Response = http::Response<Host>;
pub(crate) type NetError = http::NetError<Host>;
pub(crate) type NetRequest = http::NetRequest<Host>;

#[cfg(any(test, not(feature = "demo")))]
use std::time::Duration;
use url::Url;

/// A desktop Safari's, for the campus VPN's APM: its access policy sends any
/// other agent, ours included, to its refusal page.
#[cfg(feature = "campus-vpn")]
pub(crate) const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Host {
    Moodle,
    Kyomu,
    GetAccess,
    /// The resource proxy GetAccess hands the account and password to before
    /// it asks for the second factor.
    GetAccessRouter,
    ScienceAccount,
    IsctData,
    /// The F5 APM in front of the campus VPN.
    #[cfg(feature = "campus-vpn")]
    CampusVpn,
}

impl Host {
    pub(crate) const ALL: &[Host] = &[
        Host::Moodle,
        Host::Kyomu,
        Host::GetAccess,
        Host::GetAccessRouter,
        Host::ScienceAccount,
        Host::IsctData,
        #[cfg(feature = "campus-vpn")]
        Host::CampusVpn,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Host::Moodle => "lms.s.isct.ac.jp",
            Host::Kyomu => "kyomu0.gakumu.titech.ac.jp",
            Host::GetAccess => "portal.nap.gsic.titech.ac.jp",
            Host::GetAccessRouter => "rp.nap.gsic.titech.ac.jp",
            Host::ScienceAccount => "isct.ex-tic.com",
            Host::IsctData => http::DATA_HOST,
            #[cfg(feature = "campus-vpn")]
            Host::CampusVpn => "apm.nap.gsic.titech.ac.jp",
        }
    }

    /// The host `url` belongs to: https on the default port, no userinfo.
    pub fn of(url: &Url) -> Option<Host> {
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let name = url.host_str()?;
        Host::ALL.iter().copied().find(|host| host.name() == name)
    }

    /// Concurrent requests and the fixed spacing between request starts.
    #[cfg(any(test, not(feature = "demo")))]
    pub(crate) const fn budget(self) -> (usize, Duration) {
        match self {
            Host::Moodle => (4, Duration::from_millis(60)),
            Host::Kyomu | Host::GetAccess | Host::GetAccessRouter | Host::ScienceAccount => {
                (1, Duration::from_millis(300))
            }
            #[cfg(feature = "campus-vpn")]
            Host::CampusVpn => (1, Duration::from_millis(300)),
            Host::IsctData => (2, Duration::ZERO),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Http(http::Http);

impl Http {
    #[cfg(any(test, not(feature = "demo")))]
    pub(crate) fn new() -> Result<Self, NetError> {
        http::Http::new(Host::ALL.iter().map(|&host| {
            let builder = http::client_builder();
            #[cfg(all(target_os = "macos", feature = "campus-vpn"))]
            let builder = if host == Host::CampusVpn {
                // The macOS helper reaches the APM over IPv4. On IPv6-only
                // Wi-Fi the default path leaves through NAT64 from another
                // public address than IPv4 through CLAT, and the APM answers
                // openconnect's first request with a 302 for a session made
                // from elsewhere. So the session is made the tunnel's way.
                builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            } else {
                builder
            };
            (host.name(), host.budget(), builder)
        }))
        .map(Self)
    }

    pub(crate) async fn send(&self, request: NetRequest) -> Result<Response, NetError> {
        if Host::of(&request.url) != Some(request.host) {
            return Err(NetError::Invalid(format!(
                "URL does not belong to {}",
                request.host.name()
            )));
        }
        self.0.send(request.host.name(), request).await
    }

    pub(crate) fn report_maintenance(&self, host: Host) {
        self.0.report_maintenance(host.name());
    }

    pub(crate) fn paused_until(&self, host: Host) -> Option<i64> {
        self.0.paused_until(host.name())
    }

    pub(crate) fn probe_early(&self, host: Host) -> bool {
        self.0.probe_early(host.name())
    }
}

pub(crate) async fn read_response_limited(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, NetError> {
    http::read_response_limited(response, limit).await
}

#[cfg(test)]
#[path = "../tests/net__one_answer.rs"]
pub(crate) mod one_answer;

#[cfg(test)]
#[path = "../tests/net.rs"]
mod tests;
