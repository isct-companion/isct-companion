//! The demo's one network gate: its clients resolve public hosts only.

/// Hosts the demo's HTTP clients may resolve: public Isct-Data and the
/// announcements. The demo never checks for updates, so it reads no release
/// listing or notes.
const PUBLIC_HOSTS: [&str; 2] = [super::DATA_HOST, super::API_HOST];

/// Every client `crate::http::client_builder` makes in a demo build gets a
/// resolver that refuses every name but [`PUBLIC_HOSTS`]. The demo never
/// starts a school or cloud request on its own; this is the backstop. The
/// system proxy stays, so public Isct-Data downloads where it needs one.
pub(crate) fn network_gate(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder.dns_resolver(std::sync::Arc::new(PublicOnly))
}

struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            if !PUBLIC_HOSTS.contains(&host.as_str()) {
                return Err(format!("the demo does not reach {host}").into());
            }
            let addrs = tokio::task::spawn_blocking(move || {
                std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 0))
                    .map(|addrs| addrs.collect::<Vec<_>>())
            })
            .await??;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
