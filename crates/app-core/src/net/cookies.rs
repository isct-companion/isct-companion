//! Which `Set-Cookie` values a school response may plant in one of Core's
//! cookie jars (`crate::school_session`).

use super::Host;
use url::Url;

/// The cookies a school response from `url` may store. A cookie without
/// `Domain` is host-only and always kept. A `Domain` must cover the response
/// host and name at least a site (`isct.ac.jp`), never a suffix shared by
/// unrelated sites (`ac.jp`). Anything else, and every cookie from a
/// non-school host, is dropped: a jar must not take cookies a browser would
/// refuse.
pub(crate) fn storable(url: &Url, set_cookie: &[String]) -> Vec<String> {
    let Some(host) = Host::of(url)
        .filter(|host| *host != Host::IsctData)
        .map(Host::name)
    else {
        return Vec::new();
    };
    app_infra::http::cookies::storable(host, set_cookie)
}
