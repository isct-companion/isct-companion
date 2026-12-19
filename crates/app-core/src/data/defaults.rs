use super::*;
use app_rules::workspace::dates::japan_today;
use app_rules::workspace::initial::initial_workspace_value;

pub(super) fn now() -> String {
    crate::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// One authoritative resolver for every native consumer. User-configured
/// starts intentionally override subscribed calendar boundaries. When no
/// usable boundary exists, keep the user's selected term instead of guessing
/// from hard-coded month ranges.
pub(crate) fn current_term_for(workspace: &Value, date: chrono::NaiveDate) -> Option<String> {
    let mut starts: Vec<(chrono::NaiveDate, String, u8)> = Vec::new();
    let mut configured = HashSet::new();
    if let Some(years) = workspace
        .pointer("/academicProfile/years")
        .and_then(Value::as_array)
    {
        for year in years {
            let Some(academic_year) = year.get("academicYear").and_then(Value::as_i64) else {
                continue;
            };
            for quarter in ["1Q", "2Q", "3Q", "4Q"] {
                if let Some(start) = year
                    .pointer(&format!("/quarterStarts/{quarter}"))
                    .and_then(Value::as_str)
                    .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
                {
                    configured.insert((academic_year, quarter));
                    starts.push((start, format!("{academic_year}-{quarter}"), 2));
                }
            }
        }
    }
    if let Some(days) = workspace.get("academicCalendar").and_then(Value::as_array) {
        for day in days {
            if day.get("deletedAt").is_some() || day.get("missingSince").is_some() {
                continue;
            }
            if day.get("type").and_then(Value::as_str) != Some("quarter-start") {
                continue;
            }
            if let (Some(start), Some(year), Some(quarter)) = (
                day.get("date")
                    .and_then(Value::as_str)
                    .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()),
                day.get("academicYear").and_then(Value::as_i64),
                day.get("quarter").and_then(Value::as_str),
            ) {
                if configured.contains(&(year, quarter)) {
                    continue;
                }
                starts.push((start, format!("{year}-{quarter}"), 1));
            }
        }
    }
    starts
        .into_iter()
        .filter(|(start, _, _)| start <= &date)
        .max_by_key(|(start, _, priority)| (*start, *priority))
        .map(|(_, term, _)| term)
        .or_else(|| {
            workspace
                .get("selectedTerm")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
}

pub(super) fn empty_workspace() -> Value {
    initial_workspace_value(
        japan_today(crate::clock::now()),
        &Uuid::new_v4().to_string(),
        &now(),
    )
}
