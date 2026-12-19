//! What a web address or a request says by itself: whether a view may load
//! it, what may be saved or shown, and the form of it that is safe to open
//! again or to log. Which sites a view is for is the caller's to judge.

use super::{DenyReason, NavigationKind, NavigationRequest, NewWindowRequest};
use url::Url;

/// An address the person may type or open: HTTP or HTTPS without embedded
/// credentials, query and fragment kept. Loading it still goes through the
/// rule table.
pub fn browsing_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

/// `url`'s path without its parameters, which can hold a session
/// (`;jsessionid=`): what a log may say of it.
pub fn bare_path(url: &Url) -> &str {
    url.path().split(';').next().unwrap_or_default()
}

/// `url` as it is opened again with a GET: without its fragment and the query
/// `parameters` (matched without case) that would act or leak.
pub fn without_parameters(mut url: Url, parameters: &[&str]) -> Url {
    url.set_fragment(None);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            !parameters
                .iter()
                .any(|dropped| key.eq_ignore_ascii_case(dropped))
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if kept.len() != url.query_pairs().count() {
        url.set_query(None);
        if !kept.is_empty() {
            url.query_pairs_mut().extend_pairs(kept);
        }
    }
    url
}

/// A page that signs the person out, as its path says: the sign-in page it
/// ends on is what they asked for.
pub fn signs_out(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("logout") || path.contains("signout")
}

/// The rule table's answer before the engine applies it to a view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    Allow,
    /// New windows only: a child of the opener.
    Popup,
    External,
    Deny(DenyReason),
    /// Cancel a back/forward resubmission and step past its history entry.
    SkipEntry,
    /// Cancel a reload resubmission and load the same URL with GET. Only a
    /// page's own `location.reload()` or the engine's (iOS reloads a view
    /// whose content process ended) gets here, never a reload of the app's.
    ReloadAsGet,
}

enum Target {
    /// Documents that never reach the network and inherit their opener's
    /// origin: `about:blank`, `about:srcdoc` (editor frames, `window.open('')`),
    /// `blob:` and, below the main frame, `data:`. The one place such
    /// exceptions are listed for every shell.
    Local {
        data: bool,
    },
    Https,
    Cleartext,
    Credentials,
    Unsupported,
}

fn target(url: &Url) -> Target {
    match url.scheme() {
        "about" if matches!(url.path(), "blank" | "srcdoc") => Target::Local { data: false },
        "blob" => Target::Local { data: false },
        "data" => Target::Local { data: true },
        "https" | "http" if !url.username().is_empty() || url.password().is_some() => {
            Target::Credentials
        }
        "https" if url.host_str().is_some() => Target::Https,
        "http" if url.host_str().is_some() => Target::Cleartext,
        _ => Target::Unsupported,
    }
}

/// Whether the person asked for this load: a gesture, or a link or form the
/// engine attributes to them. `Unknown` (hosts that cannot tell) counts, so
/// an HTTP file opens in the browser instead of doing nothing.
fn user_action(kind: NavigationKind, gesture: bool) -> bool {
    gesture
        || matches!(
            kind,
            NavigationKind::Link | NavigationKind::FormSubmit | NavigationKind::Unknown
        )
}

/// The rule table for a frame navigation. A page `leaves` names opens in the
/// system browser; a frame of it stays in place.
pub fn navigation_rule<S>(request: &NavigationRequest<S>, leaves: fn(&Url) -> bool) -> Verdict {
    if let NavigationKind::FormResubmit { from_history } = request.kind {
        return match (request.main_frame, from_history) {
            (true, true) => Verdict::SkipEntry,
            (true, false) => Verdict::ReloadAsGet,
            (false, _) => Verdict::Deny(DenyReason::Resubmission),
        };
    }
    if request.main_frame && leaves(&request.url) {
        return Verdict::External;
    }
    // What a browser opens in a new tab opens in the person's browser: the
    // views have no tabs. A page they could load here goes there too.
    if request.elsewhere && matches!(target(&request.url), Target::Https | Target::Cleartext) {
        return Verdict::External;
    }
    match target(&request.url) {
        Target::Local { data: true } if request.main_frame => Verdict::Deny(DenyReason::Scheme),
        Target::Local { .. } | Target::Https => Verdict::Allow,
        Target::Credentials => Verdict::Deny(DenyReason::Credentials),
        Target::Unsupported => Verdict::Deny(DenyReason::Scheme),
        Target::Cleartext => {
            if request.main_frame && user_action(request.kind, request.user_gesture) {
                Verdict::External
            } else {
                Verdict::Deny(DenyReason::Cleartext)
            }
        }
    }
}

/// The rule table for a window a page opens (`window.open`, `target=_blank`).
pub fn new_window_rule<S>(request: &NewWindowRequest<S>, leaves: fn(&Url) -> bool) -> Verdict {
    if leaves(&request.url) {
        return Verdict::External;
    }
    match target(&request.url) {
        Target::Local { data: true } => Verdict::Deny(DenyReason::Scheme),
        Target::Local { .. } | Target::Https => Verdict::Popup,
        Target::Credentials => Verdict::Deny(DenyReason::Credentials),
        Target::Unsupported => Verdict::Deny(DenyReason::Scheme),
        Target::Cleartext if user_action(request.kind, request.user_gesture) => Verdict::External,
        Target::Cleartext => Verdict::Deny(DenyReason::Cleartext),
    }
}

/// Whether a view may save a file: anything the person can browse,
/// files a page builds itself (`blob:`, `data:`) included.
pub fn download_permitted(raw: &str) -> bool {
    browsing_url(raw).is_some()
        || Url::parse(raw).is_ok_and(|url| matches!(url.scheme(), "blob" | "data"))
}

/// Whether an attachment (`Content-Disposition: attachment`) of
/// `mime` is shown in its view instead of saved: a PDF, a raster image,
/// audio or video, none of which runs script. Everything else is saved.
/// HTML, SVG and XML shown in place would run as a page of the site's
/// origin, which the attachment header exists to prevent; notebooks, JSON
/// and text read badly as a page anyway.
pub fn attachment_shown_in_place(mime: &str) -> bool {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime == "application/pdf"
        || (mime.starts_with("image/") && !mime.contains("svg") && !mime.contains("xml"))
        || mime.starts_with("audio/")
        || mime.starts_with("video/")
}

#[cfg(test)]
#[path = "../tests/web_view__rules.rs"]
mod tests;
