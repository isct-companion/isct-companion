//! On Apple platforms an unvalidated Wi-Fi can be outside the default route.
//! Bind HTTP to its interface and DNS to its leased IPv4 address.
use super::{Network, WifiError, WifiHttp, WifiReply};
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

pub fn network(interface: &str) -> Network {
    Network::from_addresses(
        if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| entry.name == interface)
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
        let response = request.send().await.map_err(|_| WifiError::Network)?;
        Ok(WifiReply {
            status: response.status().as_u16(),
            location: response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
            body: response.text().await.map_err(|_| WifiError::Network)?,
        })
    }
}

/// After a join, the ScienceTokyo address the interface leases, within 30 s.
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
    interface: &str,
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
    let resolver = builder.build().map_err(|_| WifiError::Network)?;
    // Bound to the Wi-Fi interface: a system proxy would carry the splash
    // requests off it.
    crate::net::client_builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .interface(interface)
        .dns_resolver(Arc::new(WifiResolver(resolver)))
        .cookie_store(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| WifiError::Network)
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
