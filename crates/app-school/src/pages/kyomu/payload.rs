//! The trust boundary of a 教務Web read: source identity, completeness and
//! limits of what a page gave.
use crate::pages::SchoolParseError;
use app_rules::school::kyomu::{expected_kind, KyomuPayload, HOST};
use serde_json::Value;
use url::Url;

const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
const MAX_RECORDS: usize = 5_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KyomuStage {
    Ready,
    Unavailable,
}

/// Validates the bounded DTO produced by [`extract_page`](super::extract_page).
///
/// The reader only reads the fetched HTML. Trust starts here: source
/// identity, completeness, and collection limits are checked before
/// persistence sees it.
pub(crate) fn parse_payload(
    raw: &str,
) -> Result<(KyomuStage, Option<KyomuPayload>), SchoolParseError> {
    if raw.len() > MAX_PAYLOAD_BYTES {
        return Err("kyomu payload exceeds the size limit".into());
    }
    let payload: KyomuPayload =
        serde_json::from_str(raw).map_err(|_| "kyomu payload is not valid JSON")?;
    let url = Url::parse(&payload.source_url).map_err(|_| "kyomu source URL is invalid")?;
    if url.scheme() != "https"
        || url.host_str() != Some(HOST)
        || expected_kind(url.path()) != Some(payload.kind.as_str())
    {
        return Err("kyomu source page is not approved".into());
    }
    if payload.status == "unavailable" {
        if payload.message.trim().is_empty() {
            return Err("kyomu unavailable result has no reason".into());
        }
        return Ok((KyomuStage::Unavailable, Some(payload)));
    }
    // The extractor names the selector that rejected the page. Keep it: the
    // generic text alone cannot tell a changed layout from a closed window.
    if payload.status == "error" && !payload.message.trim().is_empty() {
        let reason: String = payload.message.trim().chars().take(256).collect();
        return Err(format!("kyomu extraction was incomplete: {reason}").into());
    }
    if payload.status != "ok"
        || !payload.data.is_object()
        || payload.data.get("complete").and_then(Value::as_bool) != Some(true)
    {
        return Err("kyomu extraction was incomplete".into());
    }
    let shape = payload
        .data
        .get("shape")
        .and_then(Value::as_str)
        .ok_or_else(|| SchoolParseError::from("kyomu payload shape is missing"))?;
    let empty = payload
        .data
        .get("empty")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let array = |key: &str| {
        payload
            .data
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| SchoolParseError::from("kyomu payload collection is missing"))
    };
    let count = match payload.kind.as_str() {
        "registrations" if shape == "registration-page" => {
            if !payload.data.get("state").is_some_and(Value::is_object) {
                return Err("kyomu registration state is missing".into());
            }
            array("courses")?.len()
        }
        "profile" if shape == "academic-profile" => {
            for field in ["department", "programme", "admittedOn"] {
                if payload
                    .data
                    .get(field)
                    .and_then(Value::as_str)
                    .is_none_or(|v| v.is_empty() || v.len() > 200)
                {
                    return Err("kyomu academic profile is incomplete".into());
                }
            }
            chrono::NaiveDate::parse_from_str(
                payload.data["admittedOn"].as_str().unwrap_or(""),
                "%Y-%m-%d",
            )
            .map_err(|_| SchoolParseError::from("kyomu admission date is invalid"))?;
            1
        }
        "declared" if shape == "declared-course-tables" => array("courses")?.len(),
        "grades" if matches!(shape, "undergraduate-grouped" | "graduate-flat") => {
            let groups = array("groups")?;
            if shape == "graduate-flat" && !groups.is_empty() {
                let sections = groups
                    .iter()
                    .filter_map(|group| group.get("section").and_then(Value::as_str))
                    .collect::<std::collections::HashSet<_>>();
                if groups.len() != 2
                    || sections.len() != 2
                    || !sections.contains("graduate")
                    || !sections.contains("undergraduate")
                {
                    return Err("kyomu graduate grade sections are incomplete".into());
                }
            }
            let mut count = 0;
            for group in groups {
                if group
                    .get("category")
                    .and_then(Value::as_str)
                    .is_none_or(|value| value.is_empty())
                {
                    return Err("kyomu grade group has no category".into());
                }
                let rows = group
                    .get("rows")
                    .and_then(Value::as_array)
                    .ok_or_else(|| SchoolParseError::from("kyomu grade rows are missing"))?;
                if rows.iter().any(|row| {
                    row.get("title")
                        .and_then(Value::as_str)
                        .is_none_or(|value| value.is_empty())
                }) {
                    return Err("kyomu grade row has no course title".into());
                }
                count += rows.len();
            }
            count
        }
        "requirements" if shape == "requirements-tables" => {
            let tables = array("tables")?;
            let mut count = 0;
            for table in tables {
                let headers = table
                    .get("headers")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        SchoolParseError::from("kyomu requirement headers are missing")
                    })?;
                let rows = table
                    .get("rows")
                    .and_then(Value::as_array)
                    .ok_or_else(|| SchoolParseError::from("kyomu requirement rows are missing"))?;
                if headers.len() < 2
                    || rows.iter().any(|row| {
                        row.get("label")
                            .and_then(Value::as_str)
                            .is_none_or(|value| value.is_empty())
                            || row.get("values").and_then(Value::as_array).is_none()
                    })
                {
                    return Err("kyomu requirement table is incomplete".into());
                }
                count += rows.len();
            }
            count
        }
        "gpa" if shape == "gpa-summary" => {
            let overall = array("overall")?;
            let terms = array("terms")?;
            let categories = array("categories")?;
            if !empty && overall.is_empty() {
                return Err("kyomu GPA summary is missing".into());
            }
            overall.len() + terms.len() + categories.len()
        }
        "registrations" | "declared" | "grades" | "requirements" | "gpa" => {
            return Err("kyomu payload shape is not supported".into())
        }
        _ => return Err("kyomu payload kind is invalid".into()),
    };
    if count == 0 && !empty {
        return Err("kyomu empty result is not explicit".into());
    }
    if count > MAX_RECORDS {
        return Err("kyomu payload exceeds the record limit".into());
    }
    Ok((KyomuStage::Ready, Some(payload)))
}
