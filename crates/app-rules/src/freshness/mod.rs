//! When a piece of school or reference data is due: the keys data is read by,
//! how old each may get, when a failed read is tried again, and what a key's
//! change makes due elsewhere. Reading, and keeping what was read when, is the
//! callers'.
use crate::freshness::backoff::delay;
use crate::freshness::failure::ReadFailure;
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

pub mod backoff;
pub mod failure;
pub mod lms;
pub mod records;
pub mod reference;

/// A kind of data with one freshness policy. Names are stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord, Serialize)]
pub enum Dataset {
    /// The enrolled course list and the timetable grids. Key: `all`.
    LmsEnrolment,
    /// Open work and upcoming events. Key: `all`.
    LmsDeadlines,
    /// One course: its structure and module details. Key: LMS course id.
    LmsCourse,
    /// One course's assignment and quiz states. Key: LMS course id.
    LmsAssign,
    /// One past month of calendar deadlines. Key: `YYYY-MM`.
    LmsHistory,
    /// One approved 教務Web page. Key: page kind (`gpa`, `grades`, …).
    KyomuPage,
    /// One Isct-Data file. Key: `{kind}/{year}`.
    Reference,
    /// The in-app announcements file Isct-Data serves outside its index.
    /// Key: its format (`v1`).
    Announcements,
}

impl Dataset {
    pub const ALL: [Dataset; 8] = [
        Self::LmsEnrolment,
        Self::LmsDeadlines,
        Self::LmsCourse,
        Self::LmsAssign,
        Self::LmsHistory,
        Self::KyomuPage,
        Self::Reference,
        Self::Announcements,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::LmsEnrolment => "lms.enrolment",
            Self::LmsDeadlines => "lms.deadlines",
            Self::LmsCourse => "lms.course",
            Self::LmsAssign => "lms.assign",
            Self::LmsHistory => "lms.history",
            Self::KyomuPage => "kyomu.page",
            Self::Reference => "reference",
            Self::Announcements => "announcements",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dataset| dataset.name() == name)
    }
}

/// How old a key's content is allowed to get, by the term it belongs to.
/// Only LMS course data distinguishes terms; other datasets use `Current`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Term {
    Current,
    /// An earlier term of the current academic year.
    Past,
    /// An earlier academic year, or a month that is over: read once, then
    /// renewed only by hand or when its content is missing.
    Frozen,
}

const HOUR: i64 = 60 * 60;

const DAY: i64 = 24 * HOUR;

/// The base TTL of a key, or `None` when a fetched key is never renewed
/// automatically.
/// Each source's own rule, by `d/0mzmh8` and the decisions under it: the
/// 学籍 page almost never changes, every other 教務 page a week.
pub fn ttl(key: &Key, term: Term) -> Option<Duration> {
    let seconds = match (key.dataset, term) {
        (_, Term::Frozen) => return None,
        (Dataset::LmsEnrolment, _) => 12 * HOUR,
        (Dataset::LmsDeadlines, _) => 2 * HOUR,
        (Dataset::LmsCourse, Term::Current) => DAY,
        (Dataset::LmsAssign, Term::Current) => 6 * HOUR,
        (Dataset::LmsCourse | Dataset::LmsAssign, Term::Past) => 30 * DAY,
        (Dataset::LmsHistory, _) => DAY,
        (Dataset::KyomuPage, _) if key.key == "profile" => 30 * DAY,
        (Dataset::KyomuPage, _) => 7 * DAY,
        (Dataset::Reference, _) => DAY,
        // Checked while the app is in the foreground only
        // (`app_jobs::school::planner::automatic_keys`).
        (Dataset::Announcements, _) => 55 * 60,
    };
    Some(Duration::seconds(seconds))
}

/// One freshness key.
#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub dataset: Dataset,
    pub key: String,
}

impl Key {
    pub fn new(dataset: Dataset, key: impl Into<String>) -> Self {
        Self {
            dataset,
            key: key.into(),
        }
    }

    pub fn lms_enrolment() -> Self {
        Self::new(Dataset::LmsEnrolment, "all")
    }

    pub fn lms_deadlines() -> Self {
        Self::new(Dataset::LmsDeadlines, "all")
    }

    pub fn lms_assignments(course_id: u64) -> Self {
        Self::new(Dataset::LmsAssign, course_id.to_string())
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.dataset.name(), self.key)
    }
}

/// What the last complete read of a key found.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Complete,
    /// The source said this content is not offered to the account (a closed
    /// 教務 window). Stored rows stay; the read still counts as current.
    Unavailable,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Unavailable => "unavailable",
        }
    }
}

/// One `dataset_state` row.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyState {
    pub dataset: String,
    pub key: String,
    pub fetched_at: Option<DateTime<Utc>>,
    pub validator: Option<String>,
    pub outcome: Option<Outcome>,
    pub message: Option<String>,
    pub failures: u32,
    pub next_eligible: Option<DateTime<Utc>>,
    pub last_error: Option<ReadFailure>,
    /// When a complete read last changed the key's rows.
    pub changed_at: Option<DateTime<Utc>>,
    /// When the key falls due because something it depends on changed,
    /// earliest first.
    pub due_marks: Vec<DateTime<Utc>>,
    pub last_used: Option<DateTime<Utc>>,
}

/// Whether a key should be read now. Ordered by urgency: missing content
/// comes before stale content.
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Due {
    /// Never fetched, or invalidated (gc, reset). Beats TTL, freezing and
    /// validators.
    Missing,
    Stale,
    Fresh,
    /// Failed recently; not before this time.
    BackingOff(DateTime<Utc>),
}

/// Automatic due check. Manual refresh ignores TTL and backoff and does not
/// call this.
pub fn due(state: Option<&KeyState>, ttl: Option<Duration>, now: DateTime<Utc>) -> Due {
    let Some(state) = state else {
        return Due::Missing;
    };
    if let Some(until) = state.next_eligible.filter(|until| *until > now) {
        return Due::BackingOff(until);
    }
    let Some(fetched) = state.fetched_at else {
        return Due::Missing;
    };
    if expires_at(fetched, ttl).is_some_and(|at| now >= at) {
        Due::Stale
    } else {
        Due::Fresh
    }
}

pub fn expires_at(fetched: DateTime<Utc>, ttl: Option<Duration>) -> Option<DateTime<Utc>> {
    ttl.map(|ttl| fetched + ttl)
}

/// Retry delay after `failures` consecutive failures: 5 min, ×3 each time,
/// at most 6 h.
pub fn backoff(failures: u32) -> Duration {
    Duration::minutes(delay(5, 3, 6 * 60, failures.saturating_sub(1)))
}

/// Which keys fall due when `key`'s content changes, and after how long:
/// the one table of these dependencies (`d/azfvr2`, beside the read-order
/// table `app_jobs::school::keys::prerequisite`). The school can compute the GPA and
/// requirements after the grades land, so they are read at once and a day
/// later (`d/aa17ta`). A deadline that moved marks its own course's
/// assignments, by row, in the deadline ingest.
pub fn dependents(key: &Key) -> Vec<(Key, Duration)> {
    match (key.dataset, key.key.as_str()) {
        (Dataset::KyomuPage, "grades") => ["gpa", "requirements"]
            .into_iter()
            .flat_map(|page| {
                [Duration::zero(), Duration::days(1)]
                    .map(|after| (Key::new(Dataset::KyomuPage, page), after))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// How one read of a key ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunOutcome {
    Complete,
    /// Validator matched; only `fetched_at` moved.
    Unchanged,
    Unavailable,
    Failed,
    Cancelled,
    SignInRequired,
    /// Nothing landed because the data it lands on is not stored yet; the
    /// key waits for it, without a failure.
    Waiting,
}

impl RunOutcome {
    /// A read that reached the school and stored its answer.
    pub fn lands(self) -> bool {
        matches!(self, Self::Complete | Self::Unchanged | Self::Unavailable)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Unchanged => "unchanged",
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::SignInRequired => "sign-in-required",
            Self::Waiting => "waiting",
        }
    }
}

/// `host/path` of a URL: no scheme, query, fragment or credentials, so
/// `sesskey`, `wstoken`, `token` and `passport` never reach the database.
pub fn source_of_url(url: &url::Url) -> String {
    format!("{}{}", url.host_str().unwrap_or(""), url.path())
}

#[cfg(test)]
#[path = "../tests/freshness.rs"]
mod tests;
