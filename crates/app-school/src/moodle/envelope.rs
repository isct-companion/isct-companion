//! Moodle's two response envelopes and the REST form encoding. Pure: no I/O.
use super::fields::{list, text};
use serde_json::Value;

/// Why a Moodle response carried no usable data.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EnvelopeError {
    /// The body is not JSON: a login page, a gateway page or a truncated body.
    NotJson,
    /// The token was refused (`invalidtoken`, `webservice_access_exception`).
    /// The response is still HTTP 200.
    InvalidToken,
    /// The mobile service or this function is not offered to this client.
    ServiceUnavailable(String),
    /// The AJAX sesskey expired or does not belong to this session.
    InvalidSesskey,
    /// The session behind the AJAX call is gone.
    SignInRequired,
    /// The site is in maintenance mode.
    Maintenance,
    /// Any other Moodle exception, by its error code. `message` and
    /// `debuginfo` are never kept: they may echo request values.
    Api(String),
}

/// What the refusal `record` (`{exception, errorcode, message}`) says.
fn classify(record: &Value) -> EnvelopeError {
    let errorcode = text(record, "errorcode").unwrap_or_default();
    match (text(record, "exception").unwrap_or_default(), errorcode) {
        (_, "invalidtoken") | ("webservice_access_exception", _) | (_, "accessexception") => {
            EnvelopeError::InvalidToken
        }
        (_, "servicenotavailable" | "enablewsdescription" | "wsdocumentationdisable")
        | (_, "webservicesnotenabled" | "mobileserviceisnotenabled") => {
            EnvelopeError::ServiceUnavailable(errorcode.to_string())
        }
        (_, "invalidsesskey") => EnvelopeError::InvalidSesskey,
        (_, "servicerequireslogin" | "requireloginerror") => EnvelopeError::SignInRequired,
        (_, "sitemaintenance") => EnvelopeError::Maintenance,
        _ => EnvelopeError::Api(if errorcode.is_empty() {
            "unknown".into()
        } else {
            errorcode.chars().take(64).collect()
        }),
    }
}

/// A REST (`webservice/rest/server.php`) body. Errors arrive as HTTP 200 with
/// `{exception, errorcode, message}`, so this runs before any success parsing.
pub(crate) fn rest_result(body: &[u8]) -> Result<Value, EnvelopeError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| EnvelopeError::NotJson)?;
    if text(&value, "errorcode").is_some() || text(&value, "exception").is_some() {
        return Err(classify(&value));
    }
    Ok(value)
}

/// An AJAX (`lib/ajax/service.php`) body for a single-call batch.
pub(crate) fn ajax_result(body: &[u8]) -> Result<Value, EnvelopeError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| EnvelopeError::NotJson)?;
    // A whole-request failure is a bare object, not a batch.
    if value.is_object() {
        return Err(classify(&value));
    }
    let first = value
        .as_array()
        .and_then(|batch| batch.first())
        .ok_or(EnvelopeError::NotJson)?;
    if first.get("error").and_then(Value::as_bool) == Some(true) {
        return Err(classify(first.get("exception").unwrap_or(&Value::Null)));
    }
    Ok(first.get("data").cloned().unwrap_or(Value::Null))
}

/// Whether a response's `warnings` mean data this key needed is missing.
///
/// The `*_by_courses` functions warn once per course the student cannot open
/// (`item: "course"`, e.g. a hidden or ended course). Those courses are not
/// readable by any transport, so they are expected rather than missing. Every
/// warning is logged by item, id and code; messages and values are not.
pub(crate) fn has_warnings(value: &Value) -> bool {
    let mut missing = false;
    for warning in list(value, "warnings") {
        let item = text(warning, "item").unwrap_or_default();
        let shown = |key: &str| warning.get(key).map(Value::to_string).unwrap_or_default();
        let (code, id) = (shown("warningcode"), shown("itemid"));
        log::info!(target: "app_school::moodle", "LMS warning item={item} itemid={id} code={code}");
        // A course or module the student cannot open (hidden, restricted,
        // not yet available) cannot be read by any transport.
        if !matches!(item, "course" | "module") {
            missing = true;
        }
    }
    missing
}

/// Moodle's form encoding of external-function arguments: arrays as
/// `name[0]`, objects as `name[key]`, booleans as `1`/`0`, nulls omitted.
pub(crate) fn form_fields(args: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(object) = args.as_object() {
        for (key, value) in object {
            flatten(key.clone(), value, &mut out);
        }
    }
    out
}

fn flatten(name: String, value: &Value, out: &mut Vec<(String, String)>) {
    match value {
        Value::Null => {}
        Value::Bool(flag) => out.push((name, if *flag { "1" } else { "0" }.into())),
        Value::Number(number) => out.push((name, number.to_string())),
        Value::String(text) => out.push((name, text.clone())),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                flatten(format!("{name}[{index}]"), item, out);
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                flatten(format!("{name}[{key}]"), item, out);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/school__moodle__envelope.rs"]
mod tests;
