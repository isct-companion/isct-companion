//! The hosts Core asks at the school, how hard each may be asked, and the
//! HTTP client that asks only them. The transport itself is `app_infra`'s.

use app_infra::http;
pub use http::{NetError, NetRequest, Response};

#[cfg(any(test, not(feature = "demo")))]
use http::{Budget, HostClient};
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

    #[cfg(any(test, not(feature = "demo")))]
    pub(crate) const fn budget(self) -> Budget {
        const SINGLE: Budget = Budget {
            concurrent: 1,
            spacing: Duration::from_millis(300),
        };
        match self {
            Host::Moodle => Budget {
                concurrent: 4,
                spacing: Duration::from_millis(60),
            },
            Host::Kyomu | Host::GetAccess | Host::GetAccessRouter | Host::ScienceAccount => SINGLE,
            #[cfg(feature = "campus-vpn")]
            Host::CampusVpn => SINGLE,
            Host::IsctData => Budget {
                concurrent: 2,
                spacing: Duration::ZERO,
            },
        }
    }
}

#[derive(Clone)]
pub struct Http(http::Http);

impl Http {
    #[cfg(any(test, not(feature = "demo")))]
    pub fn new() -> Result<Self, NetError> {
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
            HostClient {
                host: host.name(),
                budget: host.budget(),
                builder,
            }
        }))
        .map(Self)
    }

    pub(crate) async fn send(&self, request: NetRequest) -> Result<Response, NetError> {
        if Host::of(&request.url).map(Host::name) != Some(request.host) {
            return Err(NetError::Invalid(format!("URL does not belong to {}", request.host)));
        }
        self.0.send(request).await
    }

    pub fn report_maintenance(&self, host: Host) {
        self.0.report_maintenance(host.name());
    }

    pub fn paused_until(&self, host: Host) -> Option<i64> {
        self.0.paused_until(host.name())
    }

    pub(crate) fn probe_early(&self, host: &'static str) -> bool {
        self.0.probe_early(host)
    }
}

#[cfg(test)]
#[path = "tests/school__hosts.rs"]
mod tests;
