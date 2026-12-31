//! Dev builds only (`approach/mcp-dev-school-fetch`): an agent sends any
//! request to a school site and Core sends it with its own site session,
//! signing in when the session needs it. The agent names the site, the URL,
//! extra headers and the body; it never sees or sets a credential, a cookie
//! or a token, and identity provider pages are out of reach (only the LMS
//! and 教務Web hosts are). `school_fetch` reads (GET, HEAD) and recovers a
//! lost session once; `school_send` takes every other method, asks the
//! person on every call, and is never repeated after a lost session.
mod answer;
mod exchange;

#[cfg(test)]
pub(super) use answer::shown_location;

use super::registry::{Effect, Tool};
use super::{AgentError, Context};
use answer::Exchanged;
use app_infra::http::Body;
use app_school::session::Site;
use exchange::{exchange, Prepared};
use reqwest::Method;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum SiteArg {
    /// The LMS, lms.s.isct.ac.jp.
    Lms,
    /// 教務Web in Japanese, kyomu0.gakumu.titech.ac.jp.
    Kyomu,
    /// 教務Web in English: the same host, its own server session.
    KyomuEnglish,
}

impl SiteArg {
    fn site(self) -> Site {
        match self {
            Self::Lms => Site::Lms,
            Self::Kyomu => Site::Kyomu,
            Self::KyomuEnglish => Site::KyomuEnglish,
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct FetchArgs {
    site: SiteArg,
    /// An absolute https URL on the site's host.
    url: String,
    /// `GET` (the default) or `HEAD`.
    #[serde(default)]
    method: Option<String>,
    /// Extra request headers such as Referer or Accept. Cookie,
    /// Authorization, Host and the body's headers are Core's.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// Follow redirects that stay on the site's host (default true).
    #[serde(default = "yes")]
    follow_redirects: bool,
    /// A new file name (no folders) to write the body to instead of
    /// answering it inline; it goes in the system temp folder's
    /// `IsctCompanion-school-fetch/`, and the answer gives its path.
    #[serde(default)]
    save_as: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct SendArgs {
    site: SiteArg,
    /// An absolute https URL on the site's host.
    url: String,
    /// `POST`, `PUT`, `PATCH` or `DELETE`.
    method: String,
    /// Extra request headers such as Referer or X-Requested-With. Cookie,
    /// Authorization, Host and the body's headers are Core's.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: Option<BodyArg>,
    /// Follow redirects that stay on the site's host (default true); a
    /// 301, 302 or 303 continues as a GET, a 307 or 308 is answered as is.
    #[serde(default = "yes")]
    follow_redirects: bool,
    /// A new file name (no folders) to write the body to instead of
    /// answering it inline; it goes in the system temp folder's
    /// `IsctCompanion-school-fetch/`, and the answer gives its path.
    #[serde(default)]
    save_as: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum BodyArg {
    /// `application/x-www-form-urlencoded`, fields in order.
    Form { fields: Vec<Field> },
    /// `application/json`.
    Json { value: Value },
    /// Any text under its content type.
    #[serde(rename_all = "camelCase")]
    Text { content_type: String, text: String },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    value: String,
}

pub(super) struct SchoolFetch;

impl Tool for SchoolFetch {
    const NAME: &'static str = "school_fetch";
    const DESCRIPTION: &'static str = "Dev builds only. Send a GET or HEAD to the LMS or 教務Web as the signed-in person: Core adds its own session cookies, signs in when the session needs it and recovers a lost session once. Answers the status, the final URL, the redirects followed, the response headers (no Set-Cookie) and the raw body: text inline, binary as Base64 up to 1 MiB, or written to a temp file named by saveAs. Only lms.s.isct.ac.jp and kyomu0.gakumu.titech.ac.jp are reachable; sign-in pages, LMS token pages and logout are not. For other methods use school_send.";
    const EFFECT: Effect = Effect::Read;
    const OPEN_WORLD: bool = true;
    type Args = FetchArgs;
    type Output = Exchanged;

    fn run(cx: &Context<'_>, args: FetchArgs) -> Result<Exchanged, AgentError> {
        let method = match args
            .method
            .as_deref()
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            None | Some("GET") => Method::GET,
            Some("HEAD") => Method::HEAD,
            Some(other) => {
                return Err(
                    format!("school_fetch sends GET or HEAD; use school_send for {other}").into()
                )
            }
        };
        let request = Prepared::new(args.site, &args.url, method, &args.headers, Body::None)?;
        exchange(cx, request, args.follow_redirects, args.save_as.as_deref())
    }
}

pub(super) struct SchoolSend;

impl Tool for SchoolSend {
    const NAME: &'static str = "school_send";
    const DESCRIPTION: &'static str = "Dev builds only. Send a POST, PUT, PATCH or DELETE to the LMS or 教務Web as the signed-in person, with a form, JSON or text body; the person confirms every call. This can change the person's data at the school (registration, submissions, settings): say what the request does before sending it. Core adds its own session cookies and signs in when needed, but never repeats the request: when the session turns out to have expired, the call fails and a school_fetch GET to the site renews it. Answers like school_fetch. Only lms.s.isct.ac.jp and kyomu0.gakumu.titech.ac.jp are reachable; sign-in pages, LMS token pages and logout are not.";
    const EFFECT: Effect = Effect::SchoolSend;
    const OPEN_WORLD: bool = true;
    type Args = SendArgs;
    type Output = Exchanged;

    fn run(cx: &Context<'_>, args: SendArgs) -> Result<Exchanged, AgentError> {
        let method = match args.method.to_ascii_uppercase().as_str() {
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "PATCH" => Method::PATCH,
            "DELETE" => Method::DELETE,
            other => {
                return Err(
                    format!("school_send sends POST, PUT, PATCH or DELETE, not {other}").into()
                )
            }
        };
        let body = match args.body {
            None => Body::None,
            Some(BodyArg::Form { fields }) => {
                Body::Form(fields.into_iter().map(|f| (f.name, f.value)).collect())
            }
            Some(BodyArg::Json { value }) => Body::Json(value),
            Some(BodyArg::Text { content_type, text }) => {
                Body::Bytes { content_type, bytes: text.into() }
            }
        };
        let request = Prepared::new(args.site, &args.url, method, &args.headers, body)?;
        exchange(cx, request, args.follow_redirects, args.save_as.as_deref())
    }
}
