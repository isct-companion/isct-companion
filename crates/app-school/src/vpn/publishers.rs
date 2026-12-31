//! The publisher sites that go through the tunnel.

/// Publisher sites that serve the library's subscribed papers, sent through
/// the tunnel as well: they grant access by the campus address a request
/// comes from. Each is the host that serves full text; a person can change
/// the list on the card.
pub(crate) const DEFAULT_PUBLISHERS: &[&str] = &[
    "www.sciencedirect.com",
    "link.springer.com",
    "www.nature.com",
    "onlinelibrary.wiley.com",
    "ieeexplore.ieee.org",
    "pubs.acs.org",
    "journals.aps.org",
    "pubs.aip.org",
    "iopscience.iop.org",
    "www.tandfonline.com",
    "academic.oup.com",
    "www.science.org",
    "www.cambridge.org",
    "dl.acm.org",
    "pubs.rsc.org",
    "www.jstor.org",
];

/// A publisher as the person typed it, as the host name to route: a pasted
/// address loses its scheme, path and port, and case. `None` for what cannot
/// be a host name.
pub(crate) fn normalize_publisher(input: &str) -> Option<String> {
    let text = input.trim();
    let host = text
        .split_once("://")
        .map_or(text, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()?
        .rsplit('@')
        .next()?;
    let host = host
        .split(':')
        .next()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let valid = host.contains('.')
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    valid.then_some(host)
}
