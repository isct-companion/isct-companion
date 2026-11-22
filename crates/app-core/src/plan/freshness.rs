//! How fresh each key is kept, by the source-division rules (`d/0mzmh8`
//! and the decisions under it, slotledger table t59): the threshold a
//! visible page renews a key at, the shorter values a key takes while its
//! content is moving, and the reads another key's change makes due. The
//! base TTLs are `sync_state::ttl`; this module only adjusts them, so
//! `planner::evaluate` and `planner::next_due` share one rule.
use super::View;
use crate::sync_state::{self, Dataset, Key, Term};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

/// A key whose content changed this recently is on its busy-period values
/// (`d/p26m6s`): registration and grading periods show as changes before
/// any published date does.
pub(crate) const RECENT_CHANGE: Duration = Duration::days(3);

/// After the grades page changed, the GPA and requirements pages are read
/// at once and once more this much later (`d/aa17ta`): the school can
/// compute them after the single grades land.
pub(crate) const LINKED_REREAD: Duration = Duration::days(1);

/// What the planner knows of recent changes, from the read runs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Changes {
    /// The last complete read of each key that changed stored rows.
    pub(crate) keys: HashMap<Key, DateTime<Utc>>,
    /// LMS courses with an assignment row that changed after the course's
    /// own last complete read finished (the deadline list wrote it), with
    /// when it changed.
    pub(crate) assignments: HashMap<u64, DateTime<Utc>>,
}

impl Changes {
    /// Whether `key` changed within [`RECENT_CHANGE`].
    pub(crate) fn busy(&self, key: &Key, now: DateTime<Utc>) -> bool {
        self.keys
            .get(key)
            .is_some_and(|at| now - *at < RECENT_CHANGE)
    }
}

/// `sync_state::ttl` with the busy-period values: while the grades or the
/// declared courses change, they are read daily.
pub(crate) fn ttl(key: &Key, term: Term, busy: bool) -> Option<Duration> {
    let base = sync_state::ttl(key, term)?;
    let busy_ttl = match (key.dataset, key.key.as_str()) {
        (Dataset::KyomuPage, "grades" | "declared") if busy => Some(Duration::days(1)),
        _ => None,
    };
    Some(busy_ttl.map_or(base, |busy| busy.min(base)))
}

/// How old `key` may be while `view` is visible before the page renews it,
/// or `None` when the page shows it without renewing it (the finder, by its
/// TTL only).
pub(crate) fn open_threshold(view: &View, key: &Key, busy: bool) -> Option<Duration> {
    let minutes = Duration::minutes;
    match (view, key.dataset, key.key.as_str()) {
        (View::Finder { .. }, _, _) => None,
        // The registered list confirms what LMS already shows: a day,
        // fifteen minutes while it is changing.
        (View::Timetable, Dataset::KyomuPage, "registrations") if busy => Some(minutes(15)),
        (View::Timetable, Dataset::KyomuPage, "registrations") => Some(Duration::days(1)),
        (View::Grades, Dataset::KyomuPage, "gpa" | "requirements") => Some(Duration::days(1)),
        // One request per course: the deadline list says which changed
        // (`linked_due`), the rest wait an hour.
        (View::Assignments, Dataset::LmsAssign, _) => Some(Duration::hours(1)),
        _ => Some(minutes(15)),
    }
}

/// When another key's change makes `key` due, if it does: the GPA and
/// requirements pages after a grades change their last read (`fetched`)
/// predates (at once, then [`LINKED_REREAD`] later), and on an open
/// assignments page a course whose assignment rows changed after its own
/// read. `opened` says whether a visible page shows `key`.
pub(crate) fn linked_due(
    key: &Key,
    fetched: Option<DateTime<Utc>>,
    opened: bool,
    changes: &Changes,
) -> Option<DateTime<Utc>> {
    let fetched = fetched?;
    match (key.dataset, key.key.as_str()) {
        (Dataset::KyomuPage, "gpa" | "requirements") => {
            let changed = *changes.keys.get(&Key::new(Dataset::KyomuPage, "grades"))?;
            [changed, changed + LINKED_REREAD]
                .into_iter()
                .find(|at| fetched < *at)
        }
        (Dataset::LmsAssign, course) if opened => {
            let course: u64 = course.parse().ok()?;
            changes.assignments.get(&course).copied()
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/plan__freshness.rs"]
mod tests;
