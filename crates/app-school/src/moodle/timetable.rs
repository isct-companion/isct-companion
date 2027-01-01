//! The timetable grids of the LMS dashboard: the block's own quarter, and the
//! others through its filter.
use super::{
    client::{lms_url, Dashboard},
    fields::{list, text},
    KeyError, MoodleClient, MoodleError,
};
use crate::{
    hosts::NetError,
    pages::lms::{
        read_timetable, timetable_filters, timetable_shape, TimetableFilters, TimetableGrid,
    },
    session::Attempt,
};
use app_infra::http::Body;
use app_rules::school::lms::LMS_WWWROOT;
use serde_json::Value;
use std::collections::BTreeSet;
use url::Url;

/// The page the block's filter posts to.
const FILTER_PAGE: &str = "my/index.php";

/// A quarter the block's filter offers.
struct OfferedQuarter<'a> {
    /// What the form sends for its year and its quarter.
    year: &'a str,
    quarter: &'a str,
    term: String,
}

/// The timetable grids: the dashboard's current one first, then every
/// other quarter the block offers for `years` (the enrolled academic
/// years) through the block's own filter POST. Any grid that cannot be
/// read fails the whole list.
pub(super) async fn read_timetables(
    attempt: &Attempt,
    dashboard: &Dashboard,
    years: &BTreeSet<i32>,
) -> Result<Vec<TimetableGrid>, KeyError> {
    let current = read_timetable(&dashboard.html, &dashboard.url).ok_or_else(|| {
        log::warn!(target: "app_school::moodle", "LMS timetable unreadable: {}", timetable_shape(&dashboard.html));
        KeyError::new("my/", MoodleError::Malformed("timetable"))
    })?;
    let filters = timetable_filters(&dashboard.html)
        .filter(|filters| !filters.years.is_empty() && filters.quarters.len() == 4)
        .ok_or_else(|| KeyError::new("my/", MoodleError::Malformed("timetable filters")))?;

    let current_term = current.term();
    let mut grids = vec![current];
    for quarter in offered_quarters(&filters, years) {
        if quarter.term != current_term {
            grids.push(read_quarter(attempt, &filters, &quarter).await?);
        }
    }
    Ok(grids)
}

/// Every quarter of `years`, in the order the form lists them.
fn offered_quarters<'a>(
    filters: &'a TimetableFilters,
    years: &BTreeSet<i32>,
) -> Vec<OfferedQuarter<'a>> {
    let offered = filters
        .years
        .iter()
        .filter(|year| year.label.parse().is_ok_and(|year| years.contains(&year)));
    offered
        .flat_map(|year| {
            filters.quarters.iter().map(|quarter| OfferedQuarter {
                year: &year.value,
                quarter: &quarter.value,
                term: format!("{}-{}Q", year.label, quarter.label),
            })
        })
        .collect()
}

/// The grid of one quarter: the read-only year/quarter query, exactly these
/// three fields to this one endpoint.
async fn read_quarter(
    attempt: &Attempt,
    filters: &TimetableFilters,
    asked: &OfferedQuarter<'_>,
) -> Result<TimetableGrid, KeyError> {
    let url = lms_url(FILTER_PAGE).map_err(KeyError::at(FILTER_PAGE))?;
    // Keeping the form's search flag matters: without it Moodle ignores year
    // and quota.
    let form = vec![
        ("year".to_string(), asked.year.to_string()),
        ("quota".to_string(), asked.quarter.to_string()),
        ("search".to_string(), filters.search.clone()),
    ];
    let response = MoodleClient::cookie_post(attempt, url.clone(), Body::Form(form))
        .await
        .map_err(KeyError::at(FILTER_PAGE))?;
    if response.status != 200 {
        return Err(KeyError::new(FILTER_PAGE, MoodleError::Net(NetError::Http(response.status))));
    }
    let html = response
        .text()
        .map_err(|error| KeyError::new(FILTER_PAGE, MoodleError::from(error)))?;

    let expected = &asked.term;
    let grid = read_timetable(&html, &url).ok_or_else(|| {
        log::warn!(target: "app_school::moodle", "LMS timetable for {expected} unreadable: {}", timetable_shape(&html));
        KeyError::new(FILTER_PAGE, MoodleError::Malformed("timetable"))
    })?;
    if grid.term() != *expected {
        log::warn!(target: "app_school::moodle", "LMS timetable for {expected} answered {}", grid.term());
        return Err(KeyError::new(FILTER_PAGE, MoodleError::Malformed("timetable quarter")));
    }
    Ok(grid)
}

/// The generic block API returns the block's inner HTML. Reuse the same
/// school-specific parser as the cookie reader; no separate timetable rules.
pub(super) fn dashboard_timetable(answer: &Value) -> Option<TimetableGrid> {
    let block = list(answer, "blocks").iter().find(|block| {
        text(block, "name") == Some("tttimetable")
            && block.get("visible").and_then(Value::as_bool) != Some(false)
    })?;
    let content = text(block.get("contents")?, "content")?;
    let html = format!("<section data-block=\"tttimetable\">{content}</section>");
    let url = Url::parse(&format!("{LMS_WWWROOT}/my/")).ok()?;
    read_timetable(&html, &url)
}
