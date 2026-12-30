//! The timetable grids of the LMS dashboard: the block's own quarter, and the
//! others through its filter.
use super::{
    client::{lms_url, Dashboard},
    KeyError, MoodleClient, MoodleError,
};
use crate::{
    hosts::NetError,
    pages::lms::{read_timetable, timetable_filters, timetable_shape},
    session::Attempt,
};
use app_infra::http::{Body, Limits};
use app_rules::school::lms::LMS_WWWROOT;
use reqwest::Method;
use serde_json::Value;
use std::collections::BTreeSet;
use url::Url;

impl MoodleClient {
    /// The timetable grids: the dashboard's current one first, then every
    /// other quarter the block offers for `years` (the enrolled academic
    /// years) through the block's own filter POST. Any grid that cannot be
    /// read fails the whole list.
    pub(super) async fn timetables(
        &self,
        attempt: &Attempt,
        dashboard: &Dashboard,
        years: &BTreeSet<i32>,
    ) -> Result<Vec<Value>, KeyError> {
        let page = "my/index.php";
        let current = read_timetable(&dashboard.html, &dashboard.url).ok_or_else(|| {
            log::warn!(target: "app_school::moodle", "LMS timetable unreadable: {}", timetable_shape(&dashboard.html));
            KeyError::new("my/", MoodleError::Malformed("timetable"))
        })?;
        let current_term = grid_term(&current);
        let mut grids = vec![current];
        let filters = timetable_filters(&dashboard.html)
            .filter(|filters| !filters.years.is_empty() && filters.quarters.len() == 4)
            .ok_or_else(|| KeyError::new("my/", MoodleError::Malformed("timetable filters")))?;
        let post_url = lms_url(page).map_err(KeyError::at(page))?;
        for (year_value, year) in &filters.years {
            if !year.parse::<i32>().is_ok_and(|year| years.contains(&year)) {
                continue;
            }
            for (quarter_value, quarter) in &filters.quarters {
                let expected = format!("{year}-{quarter}Q");
                if current_term == expected {
                    continue;
                }
                // The read-only year/quarter query: exactly these three
                // fields to this one endpoint. Keeping the form's search flag
                // matters: without it Moodle ignores year and quota.
                let form = vec![
                    ("year".to_string(), year_value.clone()),
                    ("quota".to_string(), quarter_value.clone()),
                    ("search".to_string(), filters.search.clone()),
                ];
                let response = Self::cookie_send(
                    attempt,
                    Method::POST,
                    post_url.clone(),
                    Body::Form(form),
                    Limits::page,
                )
                .await
                .map_err(KeyError::at(page))?;
                if response.status != 200 {
                    return Err(KeyError::new(
                        page,
                        MoodleError::Net(NetError::Http(response.status)),
                    ));
                }
                let html = response
                    .text()
                    .map_err(|error| KeyError::new(page, MoodleError::from(error)))?;
                match read_timetable(&html, &post_url) {
                    Some(grid) if grid_term(&grid) == expected => grids.push(grid),
                    Some(grid) => {
                        log::warn!(target: "app_school::moodle", "LMS timetable for {expected} answered {}", grid_term(&grid));
                        return Err(KeyError::new(
                            page,
                            MoodleError::Malformed("timetable quarter"),
                        ));
                    }
                    None => {
                        log::warn!(target: "app_school::moodle", "LMS timetable for {expected} unreadable: {}", timetable_shape(&html));
                        return Err(KeyError::new(page, MoodleError::Malformed("timetable")));
                    }
                }
            }
        }
        Ok(grids)
    }
}

/// The generic block API returns the block's inner HTML. Reuse the same
/// school-specific parser as the cookie reader; no separate timetable rules.
pub(super) fn dashboard_timetable(value: &Value) -> Option<Value> {
    let blocks = value.get("blocks")?.as_array()?;
    let block = blocks.iter().find(|block| {
        block.get("name").and_then(Value::as_str) == Some("tttimetable")
            && block.get("visible").and_then(Value::as_bool) != Some(false)
    })?;
    let content = block.get("contents")?.get("content")?.as_str()?;
    let html = format!("<section data-block=\"tttimetable\">{content}</section>");
    let url = Url::parse(&format!("{LMS_WWWROOT}/my/")).ok()?;
    read_timetable(&html, &url)
}

/// `2026-3Q` of a raw grid.
pub(super) fn grid_term(grid: &Value) -> String {
    format!(
        "{}-{}Q",
        grid.get("year").and_then(Value::as_u64).unwrap_or(0),
        grid.get("quarter").and_then(Value::as_str).unwrap_or("")
    )
}
