//! Until the splash is passed, the system can keep the Wi-Fi out of the default
//! route and system DNS. Bind HTTP to the Wi-Fi and resolve names from its
//! leased IPv4 address. Android hands its own bound network over instead.
use super::{causes, Network, WifiError, WifiHttp, WifiReply};
use hickory_resolver::{
    config::{ConnectionConfig, LookupIpStrategy, NameServerConfig, ResolverConfig},
    net::runtime::TokioRuntimeProvider,
    TokioResolver,
};
use reqwest::Client;
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use url::Url;

/// The network `interface` is on: a BSD name on Apple platforms, the adapter's
/// GUID in braces on Windows.
pub fn network(interface: &str) -> Network {
    Network::from_addresses(
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| {
                #[cfg(target_os = "windows")]
                let name = &entry.adapter_name;
                #[cfg(not(target_os = "windows"))]
                let name = &entry.name;
                name == interface
            })
            .map(|entry| entry.ip()),
    )
}

impl WifiHttp for Client {
    async fn request(&self, url: &Url, form: Option<String>) -> Result<WifiReply, WifiError> {
        let request = match form {
            Some(body) => self
                .post(url.clone())
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body),
            None => self.get(url.clone()),
        };
        // The error names the cause; the URL is left out, as its query names the device.
        let failed = |error: reqwest::Error| {
            log::warn!("[campus-wifi] {}", causes(&error.without_url()));
            WifiError::Network
        };
        let response = request.send().await.map_err(failed)?;
        Ok(WifiReply {
            status: response.status().as_u16(),
            location: response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
            body: response.text().await.map_err(failed)?,
        })
    }
}

/// After a join, the ScienceTokyo address the interface leases, within 30 s.
/// The desktop app watches address changes instead.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub async fn wait_for_portal(interface: &str) -> Result<Ipv4Addr, WifiError> {
    for _ in 0..60 {
        if let Network::Portal(address) = network(interface) {
            return Ok(address);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(WifiError::NoAddress)
}

/// Use the lease's resolver when supplied. ScienceTokyo also permits public DNS before sign-in.
pub fn client(
    #[cfg_attr(target_os = "windows", allow(unused_variables))] interface: &str,
    address: Ipv4Addr,
    lease: Option<Ipv4Addr>,
) -> Result<Client, WifiError> {
    let name_servers = lease
        .into_iter()
        .chain([Ipv4Addr::new(1, 1, 1, 1)])
        .map(|server| {
            let mut udp = ConnectionConfig::udp();
            udp.bind_addr = Some(SocketAddr::new(address.into(), 0));
            NameServerConfig::new(server.into(), true, vec![udp])
        })
        .collect();
    let mut builder = TokioResolver::builder_with_config(
        ResolverConfig::from_name_servers(name_servers),
        TokioRuntimeProvider::default(),
    );
    // The Wi-Fi address is IPv4, so only A records are usable.
    builder.options_mut().ip_strategy = LookupIpStrategy::Ipv4Only;
    let resolver = builder.build().map_err(|error| {
        log::warn!("[campus-wifi] no resolver: {}", causes(&error));
        WifiError::Network
    })?;
    // Bound to the Wi-Fi interface: a system proxy would carry the splash
    // requests off it.
    let builder = crate::net::client_builder();
    #[cfg(not(target_os = "windows"))]
    let builder = builder.interface(interface);
    // Windows sends from the interface that owns the source address.
    #[cfg(target_os = "windows")]
    let builder = builder.local_address(std::net::IpAddr::V4(address));
    builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(WifiResolver(resolver)))
        .cookie_store(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| {
            log::warn!("[campus-wifi] no client: {}", causes(&error));
            WifiError::Network
        })
}

struct WifiResolver(TokioResolver);

impl reqwest::dns::Resolve for WifiResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let resolver = self.0.clone();
        Box::pin(async move {
            let found = resolver.lookup_ip(name.as_str()).await?;
            let addrs: reqwest::dns::Addrs = Box::new(
                found
                    .into_iter()
                    .map(|ip| SocketAddr::new(ip, 0))
                    .collect::<Vec<_>>()
                    .into_iter(),
            );
            Ok(addrs)
        })
    }
}
