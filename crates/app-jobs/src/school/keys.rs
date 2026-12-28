//! Which keys the sync reads, where each is read, what a read of one lands
//! on and reads beside it, and the keys a page shows or a refresh covers.
use super::{
    inputs::Inputs,
    intents::{Scope, View},
};
use crate::engine::Priority;
use app_rules::{
    freshness::{
        lms::{current_lms_term, lms_course_term},
        Dataset, Key, Term,
    },
    school::site::SchoolSite,
};
use app_school::hosts::Host;
use app_school::session::auth::SchoolAuthProfile;
use chrono::{DateTime, Utc};

/// Where a key is read: one lane per host, with that host's key budget.
/// Requests within a key are paced again by `app_school::hosts::Http`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum Lane {
    Moodle,
    Kyomu,
    IsctData,
}

impl Lane {
    /// Every lane with how many keys it reads at once.
    pub(crate) const SLOTS: [(Lane, usize); 3] =
        [(Lane::Moodle, 4), (Lane::Kyomu, 1), (Lane::IsctData, 2)];

    pub(crate) fn of(dataset: Dataset) -> Self {
        match dataset {
            Dataset::LmsEnrolment
            | Dataset::LmsDeadlines
            | Dataset::LmsCourse
            | Dataset::LmsAssign
            | Dataset::LmsHistory => Self::Moodle,
            Dataset::KyomuPage => Self::Kyomu,
            Dataset::Reference | Dataset::Announcements => Self::IsctData,
        }
    }

    pub(crate) const fn host(self) -> Host {
        match self {
            Self::Moodle => Host::Moodle,
            Self::Kyomu => Host::Kyomu,
            Self::IsctData => Host::IsctData,
        }
    }
}

/// The school profile whose session reads a dataset.
pub(crate) fn profile_of(dataset: Dataset) -> Option<SchoolAuthProfile> {
    match Lane::of(dataset) {
        Lane::Moodle => Some(SchoolAuthProfile::Science),
        Lane::Kyomu => Some(SchoolAuthProfile::TokyoTech),
        Lane::IsctData => None,
    }
}

/// The six 教務Web pages, in menu order.
pub(crate) fn kyomu_keys() -> Vec<Key> {
    app_rules::school::kyomu::PAGES
        .iter()
        .map(|page| Key::new(Dataset::KyomuPage, page.kind))
        .collect()
}

/// The one table of read order: the key whose stored rows a read of `key`
/// lands on. Until that key is read, `key` waits
/// ([`Held::Prerequisite`]) and the plan wants the prerequisite at `key`'s
/// priority.
pub(crate) fn prerequisite(key: &Key) -> Option<Key> {
    match key.dataset {
        // A course's outline lands on the course row the enrolment list
        // writes.
        Dataset::LmsCourse => Some(Key::lms_enrolment()),
        // A course's assignment states land on the rows its outline creates.
        Dataset::LmsAssign => Some(Key::new(Dataset::LmsCourse, key.key.clone())),
        Dataset::LmsEnrolment
        | Dataset::LmsDeadlines
        | Dataset::LmsHistory
        | Dataset::KyomuPage
        | Dataset::Reference
        | Dataset::Announcements => None,
    }
}

pub(super) fn read(key: &Key, inputs: &Inputs) -> bool {
    inputs
        .states
        .get(key)
        .is_some_and(|state| state.fetched_at.is_some())
}

/// `key`'s prerequisite, while it is not read.
pub(super) fn missing_prerequisite(key: &Key, inputs: &Inputs) -> Option<Key> {
    prerequisite(key).filter(|prerequisite| !read(prerequisite, inputs))
}

/// The key a read of `key` also reads, in the same operation: the declared
/// page is read with the registered list beside it, whose scope alone may
/// drop declared courses (`d/h8nbng`). A plan with both due reads the list
/// there, once ([`read_once`]).
pub(crate) fn read_beside(key: &Key) -> Option<Key> {
    (key.dataset == Dataset::KyomuPage && key.key == "declared")
        .then(|| Key::new(Dataset::KyomuPage, "registrations"))
}

/// A year's whole catalog: Isct-Data's course files of that year and the
/// subject registry their marks are matched through, shown as one run of
/// that year. The year before is part of it: quarters not published yet are
/// planned from it (`app_rules::finder::catalog_years`).
pub(super) fn catalog_keys(year: u16) -> Vec<(Key, Option<String>)> {
    use app_rules::freshness::reference::{reference_key, FileScope, COURSES_KIND, SUBJECTS_KIND};
    let courses = |year: u16| reference_key(COURSES_KIND, FileScope::AcademicYear(year.into()));
    [
        courses(year),
        courses(year.saturating_sub(1)),
        reference_key(SUBJECTS_KIND, FileScope::Subjects),
    ]
    .into_iter()
    .map(|key| (key, Some(year.to_string())))
    .collect()
}

pub(super) fn lms_all() -> [Key; 2] {
    [Key::lms_enrolment(), Key::lms_deadlines()]
}

/// The timetable grid: LMS quarter grids and 教務 registrations.
fn timetable_keys() -> Vec<Key> {
    vec![
        Key::lms_enrolment(),
        Key::new(Dataset::KyomuPage, "registrations"),
    ]
}

pub(super) fn course_keys(id: u64) -> [Key; 2] {
    [
        Key::new(Dataset::LmsCourse, id.to_string()),
        Key::lms_assignments(id),
    ]
}

/// The course and assignment keys of every current-term course.
pub(crate) fn current_course_keys(inputs: &Inputs, now: DateTime<Utc>) -> Vec<Key> {
    let current = current_lms_term(now);
    inputs
        .courses
        .iter()
        .filter(|course| lms_course_term(course, current) == Term::Current)
        .flat_map(|course| course_keys(course.id))
        .collect()
}

/// The keys a refresh button covers.
pub(crate) fn scope_keys(
    scope: &Scope,
    inputs: &Inputs,
    now: DateTime<Utc>,
) -> Vec<(Key, Option<String>)> {
    let unscoped = |keys: Vec<Key>| keys.into_iter().map(|key| (key, None)).collect::<Vec<_>>();
    match scope {
        Scope::Everything => {
            let mut keys = lms_all().to_vec();
            keys.extend(current_course_keys(inputs, now));
            keys.extend(kyomu_keys());
            keys.extend(inputs.references.iter().map(|watch| watch.key.clone()));
            keys.push(app_local::store::announcements::key());
            unscoped(keys)
        }
        Scope::Site { site: SchoolSite::ScienceLms } => {
            let mut keys = lms_all().to_vec();
            keys.extend(current_course_keys(inputs, now));
            unscoped(keys)
        }
        Scope::Site { site: SchoolSite::Kyomu } => unscoped(kyomu_keys()),
        Scope::Site { .. } => Vec::new(),
        Scope::Course { lms_course_id } => course_view_keys(*lms_course_id),
        Scope::Timetable => unscoped(timetable_keys()),
        Scope::References => unscoped(
            inputs
                .references
                .iter()
                .map(|watch| watch.key.clone())
                .chain(std::iter::once(app_local::store::announcements::key()))
                .collect(),
        ),
        Scope::Catalog { year } => catalog_keys(*year),
        Scope::LmsHistory { year, month }
            if (1000..=9999).contains(year) && (1..=12).contains(month) =>
        {
            unscoped(vec![Key::new(
                Dataset::LmsHistory,
                format!("{year:04}-{month:02}"),
            )])
        }
        Scope::LmsHistory { .. } => Vec::new(),
    }
}

/// One course page: its LMS keys.
fn course_view_keys(id: u64) -> Vec<(Key, Option<String>)> {
    if id == 0 {
        return Vec::new();
    }
    course_keys(id)
        .into_iter()
        .map(|key| (key, Some(id.to_string())))
        .collect()
}

/// How a key came to be wanted; a stronger rule wins when several apply.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Rule {
    Ttl,
    /// A visible page: the open threshold, backoff still applies.
    Open,
    /// The refresh button: TTL and backoff are ignored.
    Manual,
}

/// The keys a visible page depends on, their priority and rule.
pub(super) fn view_keys(
    view: &View,
    inputs: &Inputs,
    now: DateTime<Utc>,
) -> (Vec<(Key, Option<String>)>, Priority, Rule) {
    let unscoped = |keys: Vec<Key>| keys.into_iter().map(|key| (key, None)).collect::<Vec<_>>();
    match view {
        View::Today => (unscoped(lms_all().to_vec()), Priority::Visible, Rule::Open),
        View::Assignments => {
            let mut keys = vec![Key::lms_deadlines()];
            keys.extend(
                current_course_keys(inputs, now)
                    .into_iter()
                    .filter(|key| key.dataset == Dataset::LmsAssign),
            );
            (unscoped(keys), Priority::Visible, Rule::Open)
        }
        View::Timetable => (unscoped(timetable_keys()), Priority::Visible, Rule::Open),
        View::Course { lms_course_id } => {
            (course_view_keys(*lms_course_id), Priority::Interactive, Rule::Open)
        }
        // The catalog changes little in a year (`d/8j3ytx`): opening the
        // finder keeps its files in the background, read once their day is
        // up. A year never read is what the finder waits for (`first_read`).
        View::Finder { year } => (catalog_keys(*year), Priority::Background, Rule::Ttl),
        // Grades answer what is new; the GPA and requirements follow them
        // (`freshness::dependents`).
        View::Grades => (
            unscoped(
                ["grades", "gpa", "requirements"]
                    .into_iter()
                    .map(|page| Key::new(Dataset::KyomuPage, page))
                    .collect(),
            ),
            Priority::Visible,
            Rule::Open,
        ),
    }
}

pub(crate) fn can_run_in_background(dataset: Dataset) -> bool {
    dataset != Dataset::Announcements
}

/// Announcement reads have per-key diagnostics and retry state, but their
/// progress does not belong in the school sync snapshot.
pub(crate) fn shows_run(dataset: Dataset) -> bool {
    dataset != Dataset::Announcements
}
