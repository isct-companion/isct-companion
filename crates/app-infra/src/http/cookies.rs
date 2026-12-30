//! Filter cookie names and Domain attributes for a host the caller has accepted.

/// The `Set-Cookie` values of a response from `host` that may be kept.
pub fn storable(host: &str, set_cookie: &[String]) -> Vec<String> {
    set_cookie
        .iter()
        .filter(|value| has_name(value) && domain_covers(host, value))
        .cloned()
        .collect()
}

fn has_name(set_cookie: &str) -> bool {
    let pair = set_cookie.split(';').next().unwrap_or_default();
    pair.split_once('=')
        .is_some_and(|(name, _)| !name.trim().is_empty())
}

/// Whether the cookie is for `host` alone or for a domain of three labels or
/// more that `host` is in.
fn domain_covers(host: &str, set_cookie: &str) -> bool {
    let Some(domain) = domain_attribute(set_cookie) else {
        return true;
    };
    domain.split('.').filter(|label| !label.is_empty()).count() >= 3
        && (host == domain || host.ends_with(&format!(".{domain}")))
}

/// The last `Domain` attribute, lowercased and without its leading dot.
fn domain_attribute(set_cookie: &str) -> Option<String> {
    set_cookie
        .split(';')
        .skip(1)
        .filter_map(|attribute| attribute.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("domain"))
        .map(|(_, value)| value.trim().trim_start_matches('.').to_ascii_lowercase())
        .last()
        .filter(|domain| !domain.is_empty())
}
