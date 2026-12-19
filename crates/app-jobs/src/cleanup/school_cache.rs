//! Drops cached school content nobody has used for a long time, so the
//! database does not only grow.
//!
//! TTLs (`freshness::ttl`) say when a key is read again; gc says when its
//! content is deleted. Whatever gc deletes, it invalidates the key in the
//! same transaction, so the key reads as missing and the next open reads it
//! in full instead of renewing an empty copy by validator or freeze.
use app_local::store::{lms_course, strip_lms_course, sync_state, Connection, DataError};
use app_rules::freshness::{Dataset, Key, KeyState, Term};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

/// Module details of a past course nobody opened for this long.
const COURSE_DETAILS_UNUSED_DAYS: i64 = 180;
const RUNS_KEPT_DAYS: i64 = 30;
/// gc leaves its own run record, so it runs at most once in this time however
/// often the app starts.
const GC_EVERY_DAYS: i64 = 1;

/// What one call removed. `ran` is false when gc already ran within a day.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct GcReport {
    pub ran: bool,
    /// `lms.course` keys whose module details were stripped.
    pub(crate) courses_stripped: usize,
    pub(crate) runs_deleted: usize,
}

/// One gc pass inside the caller's transaction (`DataStore::write`).
pub(crate) fn gc(connection: &Connection, now: DateTime<Utc>) -> Result<GcReport, DataError> {
    let ran_recently = sync_state::last_gc(connection)?
        .and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
        .is_some_and(|at| now < at.with_timezone(&Utc) + Duration::days(GC_EVERY_DAYS));
    if ran_recently {
        return Ok(GcReport::default());
    }
    let mut report = GcReport {
        ran: true,
        ..GcReport::default()
    };
    for state in sync_state::list(connection, Some(Dataset::LmsCourse))? {
        if !unused(&state, now, COURSE_DETAILS_UNUSED_DAYS) {
            continue;
        }
        let Ok(lms_id) = state.key.parse::<i64>() else {
            continue;
        };
        let Some(course) = lms_course(connection, lms_id)? else {
            continue;
        };
        // Structure and assignment records stay; only details go.
        if course_term(&course, now) == Term::Current {
            continue;
        }
        strip_lms_course(connection, lms_id, now)?;
        sync_state::invalidate(connection, &Key::new(Dataset::LmsCourse, state.key))?;
        report.courses_stripped += 1;
    }
    report.runs_deleted = sync_state::drop_runs(connection, now - Duration::days(RUNS_KEPT_DAYS))?;
    sync_state::record_gc(
        connection,
        now,
        report.courses_stripped + report.runs_deleted,
    )?;
    Ok(report)
}

/// Content is stored and was neither opened nor read for `days`. A key never
/// opened counts from its last read.
fn unused(state: &KeyState, now: DateTime<Utc>, days: i64) -> bool {
    state.fetched_at.is_some()
        && state
            .last_used
            .or(state.fetched_at)
            .is_some_and(|at| at < now - Duration::days(days))
}

/// The term rule of `lms.course` keys from the course's academic year and
/// quarters. Quarter bounds by month are approximate; gc only acts on content
/// unused for half a year, which a course of the running term never is.
fn course_term(course: &Value, now: DateTime<Utc>) -> Term {
    let term =
        app_rules::workspace::dates::Term::by_month(app_rules::workspace::dates::japan_today(now));
    let academic_year = i64::from(term.year);
    let Some(year) = course.get("year").and_then(Value::as_i64) else {
        return Term::Current;
    };
    if year < academic_year {
        return Term::Frozen;
    }
    if year > academic_year {
        return Term::Current;
    }
    let current_quarter = u32::from(term.quarter);
    let last_quarter = course
        .get("quarters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|quarter| quarter.as_str()?.strip_suffix('Q')?.parse::<u32>().ok())
        .max();
    match last_quarter {
        Some(quarter) if quarter < current_quarter => Term::Past,
        _ => Term::Current,
    }
}

#[cfg(test)]
#[path = "../tests/jobs__cleanup__school_cache.rs"]
mod tests;
