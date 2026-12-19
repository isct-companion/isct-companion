//! Filter cookie names and Domain attributes for a host the caller has accepted.

pub fn storable(host: &str, set_cookie: &[String]) -> Vec<String> {
    set_cookie
        .iter()
        .filter(|value| {
            let Some((name, _)) = value
                .split(';')
                .next()
                .and_then(|pair| pair.split_once('='))
            else {
                return false;
            };
            if name.trim().is_empty() {
                return false;
            }
            match domain_attribute(value) {
                None => true,
                Some(domain) => {
                    domain.split('.').filter(|label| !label.is_empty()).count() >= 3
                        && (host == domain || host.ends_with(&format!(".{domain}")))
                }
            }
        })
        .cloned()
        .collect()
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
