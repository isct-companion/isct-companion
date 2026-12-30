//! Reader for the six approved 教務Web pages, fetched by `crate::kyomu`.
//!
//! It produces the same `KyomuPayload` the former injected reader produced,
//! so validation (`parse_payload`) and persistence (`apply_kyomu_payload`)
//! are unchanged. Structural checks reject a page whose shape is unfamiliar:
//! a missing table, an unknown header or an empty list without the page's
//! own "no data" text is an incomplete read, never an empty one.

use super::{
    declared::declared,
    gpa::gpa,
    grades::grades,
    html::{clean_text, select},
    profile::profile,
    registrations::registrations,
    requirements::requirements,
};
use app_rules::school::kyomu::{expected_kind, KyomuPayload, HOST};
use scraper::Html;
use serde_json::{json, Map, Value};

pub(super) type Read = Result<Complete, &'static str>;

pub(super) struct Complete {
    shape: &'static str,
    data: Map<String, Value>,
    empty: bool,
}

pub(super) fn complete(shape: &'static str, data: Value, empty: bool) -> Read {
    Ok(Complete {
        shape,
        data: match data {
            Value::Object(map) => map,
            _ => Map::new(),
        },
        empty,
    })
}

/// Reads one fetched page; `source_url` is the URL that was requested. The
/// caller has already turned maintenance and sign-in answers into errors.
pub(crate) fn extract_page(source_url: &str, html: &str) -> KyomuPayload {
    let document = Html::parse_document(html);
    let url = url::Url::parse(source_url).ok();
    let kind = url.as_ref().and_then(|url| expected_kind(url.path()));
    let result = |status: &str, data: Value, message: &str| KyomuPayload {
        status: status.into(),
        source_url: source_url.into(),
        kind: kind.unwrap_or("unknown").into(),
        data,
        message: message.into(),
    };
    let https = url.as_ref().is_some_and(|url| url.scheme() == "https");
    let host = url.as_ref().and_then(|url| url.host_str()).unwrap_or("");
    let root = document.root_element();
    let Some(kind) = kind.filter(|_| https && host == HOST) else {
        return result("error", json!({}), "The source page is not approved.");
    };
    // Only an explicit message in the page's error region proves that a page
    // is not offered to this account. A missing table or unfamiliar DOM is an
    // error.
    let unavailable = select(
        root,
        "#ctl00_ContentPlaceHolder1_lblError, .errorMessage, .validation-summary-errors, [role=alert]",
    )
    .into_iter()
    .map(clean_text)
    .find(|value| {
        regex!(r"(?:このページ|本機能|当機能).*(?:利用できません|対象外)")
            .is_some_and(|pattern| pattern.is_match(value))
    });
    if let Some(message) = unavailable {
        return result("unavailable", json!({}), &message);
    }
    let base = url.as_ref();
    let read = match kind {
        "profile" => profile(&document),
        "registrations" => registrations(&document, base),
        "declared" => declared(&document, base),
        "grades" => grades(&document),
        "requirements" => requirements(&document),
        _ => gpa(&document),
    };
    match read {
        Ok(Complete { shape, data, empty }) => {
            let mut object = Map::new();
            object.insert("complete".into(), true.into());
            object.insert("shape".into(), shape.into());
            object.insert("empty".into(), empty.into());
            object.extend(data);
            result("ok", Value::Object(object), "")
        }
        Err(message) => result("error", json!({}), message),
    }
}
