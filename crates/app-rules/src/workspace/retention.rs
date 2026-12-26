//! Keep the last three recovery points by revision, plus the latest per
//! UTC day for seven days and per ISO week for twenty-eight days.
use chrono::{DateTime, Datelike, Duration, Utc};
use std::collections::HashSet;

const ALWAYS_KEPT: usize = 3;
const DAILY_FOR: Duration = Duration::days(7);
const WEEKLY_FOR: Duration = Duration::days(28);

/// History only, newest revision first. The current copy is excluded.
/// Unknown and future dates survive age pruning without claiming a day or week.
/// Returns the indexes to drop in ascending order.
pub fn expired<'a>(history: impl IntoIterator<Item = &'a str>, now: DateTime<Utc>) -> Vec<usize> {
    let mut dated = history
        .into_iter()
        .enumerate()
        .filter_map(|(index, date)| {
            let date = DateTime::parse_from_rfc3339(date).ok()?.with_timezone(&Utc);
            (date <= now).then_some((index, date))
        })
        .collect::<Vec<_>>();
    // A clock change can put the most recent revision last by date.
    dated.sort_by_key(|&(index, date)| (std::cmp::Reverse(date), index));
    let (mut days, mut weeks) = (HashSet::new(), HashSet::new());
    let mut expired = Vec::new();
    for (index, date) in dated {
        let age = now - date;
        let day = date.date_naive();
        let week = date.iso_week();
        let keep = index < ALWAYS_KEPT
            || (age <= DAILY_FOR && !days.contains(&day))
            || (age <= WEEKLY_FOR && !weeks.contains(&week));
        if keep {
            days.insert(day);
            weeks.insert(week);
        } else {
            expired.push(index);
        }
    }
    expired.sort_unstable();
    expired
}

#[cfg(test)]
#[path = "../tests/workspace__retention.rs"]
mod tests;
