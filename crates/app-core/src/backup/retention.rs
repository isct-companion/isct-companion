//! Cloud history thins out with age: the three newest copies, the newest of
//! each day for a week, and the newest of each week for four weeks; nothing
//! older. The three newest always stay, so a workspace nobody touched for
//! months still has its last versions. At most about fifteen copies remain,
//! few enough to read as one short list.
use chrono::{DateTime, Duration, Utc};
use std::collections::HashSet;

const ALWAYS_KEPT: usize = 3;
const DAILY_FOR: Duration = Duration::days(7);
const WEEKLY_FOR: Duration = Duration::days(28);

/// Indexes of `dates` the history drops at `now`. Buckets are fixed UTC days
/// and weeks (Monday to Sunday), so a copy kept for its day is not dropped
/// later for the same day. Unknown and future dates are never dropped and
/// never count as newer.
pub(crate) fn expired<'a>(
    dates: impl IntoIterator<Item = &'a str>,
    now: DateTime<Utc>,
) -> Vec<usize> {
    let mut dated = dates
        .into_iter()
        .enumerate()
        .filter_map(|(index, date)| {
            let date = DateTime::parse_from_rfc3339(date).ok()?.with_timezone(&Utc);
            (date <= now).then_some((index, date))
        })
        .collect::<Vec<_>>();
    // Newest first; equal dates keep their given order.
    dated.sort_by_key(|&(index, date)| (std::cmp::Reverse(date), index));
    let (mut days, mut weeks) = (HashSet::new(), HashSet::new());
    let mut expired = Vec::new();
    for (rank, (index, date)) in dated.into_iter().enumerate() {
        let age = now - date;
        let day = date.timestamp().div_euclid(86_400);
        // 1970-01-01 was a Thursday; shifting by three days starts weeks on Monday.
        let week = (day + 3).div_euclid(7);
        let keep = rank < ALWAYS_KEPT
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
#[path = "../tests/backup__retention.rs"]
mod tests;
