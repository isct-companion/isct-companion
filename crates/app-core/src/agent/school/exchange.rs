//! One request to a school site on Core's own session: what an agent may ask
//! for, the redirects it follows, and a session that turns out to have expired.
use super::answer::{body, header_lines, save_path, Exchanged};
use super::SiteArg;
use crate::agent::{runtime, AgentError, Context};
use app_infra::http::{Body, BoxFuture, Limits};
use app_school::{
    hosts::{Host, NetError, NetRequest, Response},
    kyomu,
    session::{AccountWait, Attempt, Blocked, OpError, Operation, RunError, Site},
};
use reqwest::{header::HeaderName, Method};
use std::{collections::BTreeMap, time::Duration};
use url::Url;

/// Within the MCP adapter's own request timeout.
const CALL_DEADLINE: Duration = Duration::from_secs(55);
const MAX_REDIRECTS: usize = 10;
/// The largest answer read; beyond it the call fails.
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Headers Core sets itself or that would carry a credential.
const FORBIDDEN_HEADERS: [&str; 8] = [
    "cookie",
    "authorization",
    "proxy-authorization",
    "host",
    "content-length",
    "content-type",
    "transfer-encoding",
    "connection",
];
/// LMS pages out of reach, matched anywhere in the decoded path (the LMS
/// lives under a yearly prefix such as `/2025/`): sign-in, logout and the
/// token service (`/login/`), the page listing the person's web service
/// tokens, and the mobile app launch that mints one.
const LMS_BLOCKED: [&str; 3] = ["/login/", "/user/managetoken.php", "/admin/tool/mobile/"];
/// 教務Web's sign-in entry: it always goes through GetAccess, which a run
/// would read as a lost session and sign in again, then pause the account.
const KYOMU_BLOCKED: [&str; 1] = ["/titech/default.aspx"];

/// A checked request: on the site's host, outside the blocked pages, with
/// only the agent's own headers.
pub(super) struct Prepared {
    site: Site,
    method: Method,
    url: Url,
    headers: Vec<(HeaderName, String)>,
    body: Body,
}

impl Prepared {
    pub(super) fn new(
        site: SiteArg,
        url: &str,
        method: Method,
        headers: &BTreeMap<String, String>,
        body: Body,
    ) -> Result<Self, AgentError> {
        let site = site.site();
        let url = Url::parse(url).map_err(|error| format!("url: {error}"))?;
        if Host::of(&url) != Some(site.host()) {
            return Err(format!("url must be https on {}", site.host().name()).into());
        }
        if blocked(site, &url) {
            return Err(format!("{} is not reachable through this tool", url.path()).into());
        }
        let headers = headers
            .iter()
            .map(|(name, value)| {
                let lower = name.to_ascii_lowercase();
                if FORBIDDEN_HEADERS.contains(&lower.as_str()) {
                    return Err(AgentError::from(format!("header {name} is set by Core")));
                }
                let name = HeaderName::from_bytes(lower.as_bytes())
                    .map_err(|_| format!("header name {name} is invalid"))?;
                if value.contains(['\r', '\n']) {
                    return Err(format!("header {name} has a line break").into());
                }
                Ok((name, value.clone()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { site, method, url, headers, body })
    }
}

impl Prepared {
    fn is_read(&self) -> bool {
        matches!(self.method, Method::GET | Method::HEAD)
    }
}

/// Whether `url` is out of reach: its path percent-decoded, lowercased and
/// with repeated slashes folded, as a server would read it.
fn blocked(site: Site, url: &Url) -> bool {
    let decoded = percent_encoding::percent_decode_str(url.path())
        .decode_utf8_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let mut path = String::with_capacity(decoded.len());
    for character in decoded.chars() {
        if !(character == '/' && path.ends_with('/')) {
            path.push(character);
        }
    }
    let fragments: &[&str] = match site {
        Site::Lms => &LMS_BLOCKED,
        Site::Kyomu | Site::KyomuEnglish => &KYOMU_BLOCKED,
    };
    fragments.iter().any(|fragment| path.contains(fragment))
}

/// Runs the request on the site's session and shapes the answer.
pub(super) fn exchange(
    cx: &Context<'_>,
    request: Prepared,
    follow: bool,
    save_as: Option<&str>,
) -> Result<Exchanged, AgentError> {
    let save_to = save_as.map(save_path).transpose()?;
    let sessions = cx.sessions;
    let site = request.site;
    let permit = sessions.permit(site.profile()).ok_or_else(|| {
        AgentError::Unavailable(
            "the school account cannot be used now: it is signed out, not set up or switching"
                .into(),
        )
    })?;
    let mut operation = Exchange { request: &request, follow };
    let Answered { response, redirects } = runtime()?
        .block_on(async {
            let deadline = tokio::time::Instant::now() + CALL_DEADLINE;
            sessions.run(site, &permit, deadline, &mut operation).await
        })
        .map_err(run_error)?;
    let body = body(&response, save_to)?;
    Ok(Exchanged {
        status: response.status,
        url: response.url.to_string(),
        redirects,
        headers: header_lines(&response),
        body,
    })
}

struct Exchange<'a> {
    request: &'a Prepared,
    follow: bool,
}

/// What the site answered, after the redirects followed.
struct Answered {
    response: Response,
    redirects: Vec<String>,
}

enum ExchangeError {
    /// The site answered with its sign-in: the session had expired.
    SignedOut {
        /// The request is a GET or HEAD, so the run may send it again.
        replayable: bool,
        /// The site answered the request itself and the sign-in came on a
        /// redirect followed after it: a write may have taken effect.
        answered: bool,
    },
    Net(NetError),
}

impl OpError for ExchangeError {
    fn signed_out(&self) -> bool {
        match self {
            Self::SignedOut { replayable, .. } => *replayable,
            Self::Net(error) => error.signed_out(),
        }
    }
}

/// What an answer leads to.
enum Next {
    Done,
    SignIn,
    Follow(Url),
}

impl Operation for Exchange<'_> {
    type Output = Answered;
    type Error = ExchangeError;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<Answered, ExchangeError>> {
        Box::pin(async move {
            let request = self.request;
            let mut method = request.method.clone();
            let mut body = request.body.clone();
            let mut url = request.url.clone();
            let mut redirects = Vec::new();
            loop {
                let sent = attempt.send(NetRequest {
                    host: request.site.host().name(),
                    method: method.clone(),
                    url: url.clone(),
                    headers: request.headers.clone(),
                    body: body.clone(),
                    limits: Limits {
                        max_bytes: MAX_BYTES,
                        deadline: CALL_DEADLINE,
                    },
                });
                let response = sent.await.map_err(ExchangeError::Net)?;
                let next = match self.after(&response, &method, &url, redirects.len()) {
                    Next::Done => return Ok(Answered { response, redirects }),
                    Next::SignIn => {
                        return Err(ExchangeError::SignedOut {
                            replayable: request.is_read(),
                            answered: !redirects.is_empty(),
                        })
                    }
                    Next::Follow(next) => next,
                };
                if matches!(response.status, 301..=303) {
                    if method != Method::HEAD {
                        method = Method::GET;
                    }
                    body = Body::None;
                }
                redirects.push(next.to_string());
                url = next;
            }
        })
    }
}

impl Exchange<'_> {
    /// What to do after `response` to a `method` request for `url`, the
    /// `followed`th redirect so far.
    fn after(&self, response: &Response, method: &Method, url: &Url, followed: usize) -> Next {
        let site = self.request.site;
        if !(300..400).contains(&response.status) {
            return match shows_sign_in(site, url, response) {
                true => Next::SignIn,
                false => Next::Done,
            };
        }

        let location = response.location();
        let next = location.as_deref();
        let Some(next) = next.and_then(|location| url.join(location.trim()).ok()) else {
            return Next::Done;
        };
        if sends_to_sign_in(site, response.status, location.as_deref(), &next) {
            return Next::SignIn;
        }
        // A 307 or 308 repeats the request, which a write never is.
        let repeatable = match response.status {
            301..=303 => true,
            307 | 308 => matches!(*method, Method::GET | Method::HEAD),
            _ => false,
        };
        let allowed = self.follow
            && followed < MAX_REDIRECTS
            && Host::of(&next) == Some(site.host())
            && !blocked(site, &next);
        if repeatable && allowed {
            Next::Follow(next)
        } else {
            Next::Done
        }
    }
}

/// A redirect that means the site's session is gone: 教務Web's own rule,
/// and for the LMS its login page or an identity provider. Not the LMS
/// readers' `sign_in_redirect`: they call fixed endpoints, where leaving the
/// LMS can only mean sign-in, but any LMS page may send a person to another
/// site (a URL resource, an external tool); taking that for a lost session
/// would sign in again, see the same redirect and pause the account.
fn sends_to_sign_in(site: Site, status: u16, location: Option<&str>, next: &Url) -> bool {
    match site {
        Site::Kyomu | Site::KyomuEnglish => {
            kyomu::classify(status, location) == kyomu::Reply::SessionExpired
        }
        Site::Lms => match Host::of(next) {
            Some(Host::Moodle) => next.path().contains("/login/"),
            Some(Host::ScienceAccount | Host::GetAccess | Host::GetAccessRouter) => true,
            _ => false,
        },
    }
}

/// A page that is 教務Web's sign-in, served with a 200 instead of a
/// redirect. The LMS always redirects to its login page.
fn shows_sign_in(site: Site, url: &Url, response: &Response) -> bool {
    matches!(site, Site::Kyomu | Site::KyomuEnglish)
        && response
            .content_type()
            .is_some_and(|content_type| content_type.to_ascii_lowercase().contains("html"))
        && response
            .text()
            .is_ok_and(|html| kyomu::shows_sign_in(url, &html))
}

fn run_error(error: RunError<ExchangeError>) -> AgentError {
    let unavailable = |message: String| AgentError::Unavailable(message);
    match error {
        RunError::Op(ExchangeError::SignedOut {
            replayable: false,
            answered: true,
        }) => AgentError::Conflict(
            "the site answered the request with a redirect that led to its sign-in, so the request may have taken effect; check with school_fetch before sending it again"
                .into(),
        ),
        RunError::Op(ExchangeError::SignedOut {
            replayable: false, ..
        }) => AgentError::Conflict(
            "the site's session had expired, so the request was not sent again; a school_fetch GET to the site renews it"
                .into(),
        ),
        RunError::Op(ExchangeError::SignedOut { .. }) => {
            unavailable("the site still asked to sign in after a fresh session".into())
        }
        RunError::Op(ExchangeError::Net(error)) | RunError::Net(error) => {
            unavailable(format!("the request failed: {error}"))
        }
        RunError::Blocked(Blocked { wait, .. }) => unavailable(match wait {
            AccountWait::Person => {
                "the account needs the person: sign in or fix its credentials in the app".into()
            }
            AccountWait::Paused { until } => format!("sign-in is paused until {until}"),
        }),
        RunError::Offline => unavailable("the device is offline".into()),
        RunError::Cancelled => unavailable("the account changed while the request ran".into()),
        RunError::Deadline => unavailable("the school did not answer in time".into()),
    }
}
