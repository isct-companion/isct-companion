//! Addresses of the school: which belong to its websites, which Core may
//! fetch or load on its own, and which of them ask for a sign-in. What the
//! app does about one is the caller's to decide.

use super::auth::SchoolAuthProfile;
use app_rules::school::site::SchoolSite;
use url::Url;

/// The registrable domains of both accounts' school websites
/// (`adpt_isct::urls`). Every cookie under them belongs to a school session.
pub(crate) fn school_domains() -> impl Iterator<Item = &'static str> {
    adpt_isct::urls::SCIENCE_DOMAINS
        .iter()
        .chain(adpt_isct::urls::TOKYO_TECH_DOMAINS)
        .copied()
}

/// Whether a cookie's or a website data record's domain
/// (`.lms.s.isct.ac.jp`, `isct.ac.jp`) is a school website's, which a clear
/// of the views' shared store removes.
pub fn is_school_domain(domain: &str) -> bool {
    school_domains().any(|registrable| domain_under(domain, registrable))
}

/// A web page whose host is neither under the school domains nor a school
/// sign-in host: a page the person reached out of a school site, or an
/// outside course link the reader shows.
pub(crate) fn outside_school(raw: &str) -> bool {
    Url::parse(raw)
        .ok()
        .filter(|url| matches!(url.scheme(), "https" | "http"))
        .and_then(|url| url.host_str().map(str::to_owned))
        .is_some_and(|host| {
            !school_domains().any(|school| domain_under(&host, school))
                && SchoolAuthProfile::for_auth_host(&host).is_none()
        })
}

/// Whether a cookie or website-data domain (`.lms.s.isct.ac.jp`,
/// `isct.ac.jp`) is `registrable` or under it.
pub(crate) fn domain_under(domain: &str, registrable: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    domain == registrable || domain.ends_with(&format!(".{registrable}"))
}

/// A URL school automation may load: HTTPS to a site with an adapter
/// (`SchoolSite::for_url`) or a school identity provider, without embedded
/// credentials. Core's own school requests and page scripts are bounded by
/// this; what the person browses is not.
pub fn automation_target(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && (SchoolSite::for_url(raw).is_some() || SchoolAuthProfile::for_auth_host(host).is_some()))
    .then_some(url)
}

/// A URL Core fetches a school file from: HTTPS on the default port to a
/// host under the school domains, without embedded credentials. Wider than
/// `automation_target`: a page the person reads may link a file on
/// `www.isct.ac.jp`, which has no adapter but is still a school host, and
/// school hosts are reached only through a WebView or Core
/// (`constraint/school-network-two-stacks`). Every redirect hop is checked.
pub(crate) fn school_file_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            !host.starts_with('.')
                && school_domains().any(|school| host.ends_with(&format!(".{school}")))
        }))
    .then_some(url)
}

/// `url`'s path without its parameters, which can hold a session
/// (TSUBAME's `;jsessionid=`): what a log may say of it.
pub(crate) fn bare_path(url: &Url) -> &str {
    url.path().split(';').next().unwrap_or_default()
}

/// An address the person may type or open: HTTP or HTTPS without embedded
/// credentials, query and fragment kept. This grants no automation authority
/// (`automation_target`), and loading it still goes through the rule table.
pub fn browsing_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

/// Whether a loaded or fetched URL is a school sign-in page: an identity
/// provider's credential step, or a service's own login or SSO hand-off route
/// such as the LMS `/login/` and `/auth/` pages. This is the single sign-in
/// detector shared by the browser engine and the LMS downloaders.
pub(crate) fn is_login_url(url: &Url) -> bool {
    is_sign_in_page(url)
        || url
            .path_segments()
            .is_some_and(|mut segments| segments.any(|segment| LOGIN_SEGMENTS.contains(&segment)))
}

/// The path segments of a service's own login or SSO hand-off route.
pub(crate) const LOGIN_SEGMENTS: [&str; 2] = ["login", "auth"];
/// TSUBAME's host, and the paths (before `;`, without the trailing `/`) it
/// answers a page with when its session is missing (`signed_out_site`).
pub(crate) const TSUBAME_HOST: &str = "portal.t4.gsic.titech.ac.jp";
pub(crate) const TSUBAME_SIGN_IN_PATHS: [&str; 2] = ["/ptl", "/ptl/requestLogin"];
/// GetAccess's host and resource list, and the start of the `ReturnUrl` of
/// a 教務Web page sent there signed out (`signed_out_site`).
pub(crate) const GETACCESS_HOST: &str = "portal.nap.gsic.titech.ac.jp";
pub(crate) const GETACCESS_RESOURCE_LIST: &str = "/GetAccess/ResourceList";
pub(crate) const KYOMU_RETURN_PREFIX: &str = "/titech/";

/// A page that asks for a sign-in: the identity provider's, or a site's own
/// (`signed_out_site`).
pub(crate) fn is_sign_in_page(url: &Url) -> bool {
    is_identity_login(url) || signed_out_site(url).is_some()
}

/// The site whose missing or ended session shows as the page at `url`,
/// instead of the identity provider's sign-in page; the site's entry page
/// signs in with the account (`SchoolSite::start_url`).
///
/// TSUBAME answers every page with `/ptl/`, its sign-in by a mailed one-time
/// code (`/ptl/requestLogin`), and writes a new session into the path
/// (`/ptl/;jsessionid=…`), which it then answers 404. 教務Web sends a page to
/// GetAccess's resource list with the page in `ReturnUrl`, which GetAccess
/// never returns to: with the account signed in there, the list itself is
/// shown. Without `ReturnUrl` the list is the Tokyo Tech portal's own page.
pub(crate) fn signed_out_site(url: &Url) -> Option<SchoolSite> {
    let path = bare_path(url);
    match url.host_str()? {
        TSUBAME_HOST if TSUBAME_SIGN_IN_PATHS.contains(&path.trim_end_matches('/')) => {
            Some(SchoolSite::Tsubame)
        }
        GETACCESS_HOST
            if path == GETACCESS_RESOURCE_LIST
                && url.query_pairs().any(|(key, value)| {
                    key.eq_ignore_ascii_case("ReturnUrl")
                        && value.to_ascii_lowercase().starts_with(KYOMU_RETURN_PREFIX)
                }) =>
        {
            Some(SchoolSite::Kyomu)
        }
        _ => None,
    }
}

/// An identity-provider page where saved credentials can be entered.
pub(crate) fn is_identity_login(url: &Url) -> bool {
    url.host_str()
        .and_then(SchoolAuthProfile::for_auth_host)
        .is_some()
        && is_login_step(url)
}

fn is_login_step(url: &Url) -> bool {
    let path = url.path().trim_end_matches('/');
    match url.host_str() {
        Some("isct.ex-tic.com") => matches!(
            path,
            "/auth" | "/auth/session" | "/auth/session/second_factor"
        ),
        Some("portal.nap.gsic.titech.ac.jp" | "portal.titech.ac.jp") => {
            matches!(path, "" | "/portal.pl" | "/GetAccess/Login")
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../tests/school__session__address.rs"]
mod tests;
