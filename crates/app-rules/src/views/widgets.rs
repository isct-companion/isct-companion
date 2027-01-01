//! The display-only contract shared by WidgetKit and Glance.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::freshness::lms::{current_lms_term, lms_course_term, StoredLmsCourse};
use crate::freshness::records::FreshnessRecords;
use crate::freshness::reference::{reference_key, FileScope};
use crate::freshness::{expires_at, ttl, Key, Term};
use crate::schedule::calendar::academic_year_of;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::assignment_boundaries;
use crate::views::assignment_board::open_assignments;
use crate::views::timetable::calendar_between;
use crate::views::today::{class_moment, timed_classes, TodayClass, TodayPhase, LOOKAHEAD_DAYS};
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::contracts::Workspace;
use crate::workspace::dates::{at, parse_civil_date, parse_timestamp, tokyo_date};
use crate::workspace::periods::teaching_periods;
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const SCHEMA_VERSION: u32 = 1;
const COVERAGE_DAYS: i64 = 7;
const SCHOOL_TIME_ZONE: &str = "Asia/Tokyo";

pub const READS: &[WorkspaceChange] = &[
    WorkspaceChange::Courses,
    WorkspaceChange::Registrations,
    WorkspaceChange::Calendar,
    WorkspaceChange::Exams,
    WorkspaceChange::Plans,
    WorkspaceChange::Assignments,
    WorkspaceChange::Events,
    WorkspaceChange::Freshness,
    WorkspaceChange::Settings,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WidgetKind {
    Courses,
    Assignments,
}

impl WidgetKind {
    pub const ALL: [Self; 2] = [Self::Courses, Self::Assignments];
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WidgetDestination {
    Course { key: String, date: String },
    Assignment { id: String },
    Timetable,
    Assignments,
    Sync,
}

impl WidgetDestination {
    pub fn from_url(url: &url::Url) -> Option<Self> {
        if url.scheme() != "isctcompanion" || url.host_str() != Some("widget") {
            return None;
        }
        let param = |name| {
            url.query_pairs()
                .find(|(key, value)| key == name && !value.is_empty())
                .map(|(_, value)| value.into_owned())
        };
        Some(match url.path() {
            "/course" => Self::Course {
                key: param("key")?,
                date: param("date")?,
            },
            "/assignment" => Self::Assignment { id: param("id")? },
            "/timetable" => Self::Timetable,
            "/assignments" => Self::Assignments,
            "/sync" => Self::Sync,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Availability {
    Fresh,
    Cached,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    key: String,
    fetched_at: Option<DateTime<Utc>>,
    stale_at: Option<DateTime<Utc>>,
}

impl Source {
    fn read(freshness: &FreshnessRecords, key: Key, term: Term) -> Self {
        let name = key.to_string();
        let known = freshness.freshness.get(&name);
        let fetched_at = known
            .and_then(|known| parse_timestamp(known.fetched_at.as_deref()?).ok())
            .map(|at| at.to_utc());
        Self {
            key: name,
            fetched_at,
            stale_at: fetched_at.and_then(|at| expires_at(at, ttl(&key, term))),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Freshness {
    availability: Availability,
    coverage_complete: bool,
    updated_at: Option<DateTime<Utc>>,
}

impl Freshness {
    fn at(sources: &[Source], now: DateTime<FixedOffset>) -> Self {
        let coverage_complete = sources.iter().all(|source| source.fetched_at.is_some());
        let availability = if !coverage_complete {
            Availability::Unknown
        } else if sources
            .iter()
            .any(|source| source.stale_at.is_some_and(|at| at <= now))
        {
            Availability::Cached
        } else {
            Availability::Fresh
        };
        Self {
            availability,
            coverage_complete,
            updated_at: sources.iter().filter_map(|source| source.fetched_at).min(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CourseRow {
    title: String,
    room: String,
    color: String,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    date: String,
    destination: WidgetDestination,
}

impl From<&TodayClass> for CourseRow {
    fn from(item: &TodayClass) -> Self {
        let block = &item.occurrence;
        Self {
            title: block.title.clone(),
            room: block.room_label.clone(),
            color: block.color.clone(),
            starts_at: item.starts_at.to_utc(),
            ends_at: item.ends_at.to_utc(),
            date: block.date.clone(),
            destination: WidgetDestination::Course {
                key: block.key.clone(),
                date: block.date.clone(),
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CourseContent {
    date: String,
    phase: TodayPhase,
    freshness: Freshness,
    primary: Option<CourseRow>,
    upcoming: Vec<CourseRow>,
    today: Vec<CourseRow>,
    destination: WidgetDestination,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssignmentRow {
    title: String,
    course_title: Option<String>,
    color: Option<String>,
    due_at: Option<DateTime<Utc>>,
    overdue: bool,
    pinned: bool,
    destination: WidgetDestination,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssignmentContent {
    freshness: Freshness,
    rows: Vec<AssignmentRow>,
    destination: WidgetDestination,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<T> {
    effective_at: DateTime<Utc>,
    content: T,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalContent {
    message_key: &'static str,
    destination: WidgetDestination,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    schema_version: u32,
    locale: String,
    content_language: String,
    school_time_zone: &'static str,
    coverage_start: DateTime<Utc>,
    coverage_end: DateTime<Utc>,
    terminal_content: TerminalContent,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetHashes {
    pub courses: String,
    pub assignments: String,
}

impl WidgetHashes {
    pub fn get(&self, kind: WidgetKind) -> &str {
        match kind {
            WidgetKind::Courses => &self.courses,
            WidgetKind::Assignments => &self.assignments,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetPublication {
    #[serde(flatten)]
    contract: Contract,
    pub generated_at: DateTime<Utc>,
    pub content_hash: WidgetHashes,
    course_freshness: Vec<Source>,
    assignment_freshness: Vec<Source>,
    course_entries: Vec<Entry<CourseContent>>,
    assignment_entries: Vec<Entry<AssignmentContent>>,
}

impl WidgetPublication {
    pub fn metrics(&self) -> (usize, usize) {
        (self.course_entries.len(), self.assignment_entries.len())
    }

    pub fn renew_at(&self) -> DateTime<Utc> {
        self.contract.coverage_start + Duration::days(1)
    }

    pub fn display_boundaries(&self, kind: WidgetKind) -> Vec<DateTime<Utc>> {
        let mut times: Vec<_> = match kind {
            WidgetKind::Courses => entry_times(&self.course_entries).collect(),
            WidgetKind::Assignments => entry_times(&self.assignment_entries).collect(),
        };
        times.push(self.contract.coverage_end);
        times
    }
}

fn entry_times<T>(entries: &[Entry<T>]) -> impl Iterator<Item = DateTime<Utc>> + '_ {
    entries.iter().map(|entry| entry.effective_at)
}

fn hash(
    contract: &Contract,
    sources: &[Source],
    entries: &[Entry<impl Serialize>],
) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(&(contract, sources, entries))?;
    Ok(data_encoding::HEXLOWER.encode(&Sha256::digest(bytes)))
}

fn entry<T: Eq>(entries: &mut Vec<Entry<T>>, time: DateTime<FixedOffset>, content: T) {
    if entries.last().is_none_or(|last| last.content != content) {
        entries.push(Entry {
            effective_at: time.to_utc(),
            content,
        });
    }
}

fn source_boundaries(sources: &[Source]) -> impl Iterator<Item = DateTime<FixedOffset>> + '_ {
    sources
        .iter()
        .filter_map(|source| source.stale_at)
        .map(|date| date.fixed_offset())
}

fn course_content(
    time: DateTime<FixedOffset>,
    today: &[TodayClass],
    later: &[Vec<TodayClass>],
    sources: &[Source],
) -> CourseContent {
    let moment = class_moment(time, today, later);
    let freshness = Freshness::at(sources, time);
    let mut upcoming = moment.upcoming.iter();
    let primary = moment
        .current
        .as_ref()
        .or_else(|| upcoming.next())
        .map(CourseRow::from);
    let destination = match &primary {
        Some(row) => row.destination.clone(),
        None if freshness.coverage_complete => WidgetDestination::Timetable,
        None => WidgetDestination::Sync,
    };
    CourseContent {
        date: tokyo_date(time),
        phase: moment.phase,
        freshness,
        primary,
        upcoming: upcoming.take(2).map(CourseRow::from).collect(),
        today: today.iter().map(CourseRow::from).collect(),
        destination,
    }
}

fn assignment_content(
    workspace: &Workspace,
    time: DateTime<FixedOffset>,
    sources: &[Source],
) -> Result<AssignmentContent, RuleError> {
    let rows = open_assignments(workspace, time)?
        .into_iter()
        .map(|item| {
            let overdue = item.overdue();
            Ok(AssignmentRow {
                title: item.title,
                course_title: item.course_title,
                color: item.color,
                due_at: item
                    .due_at
                    .as_deref()
                    .map(parse_timestamp)
                    .transpose()?
                    .map(|at| at.to_utc()),
                overdue,
                pinned: item.pinned,
                destination: WidgetDestination::Assignment { id: item.assignment_id },
            })
        })
        .collect::<Result<Vec<_>, RuleError>>()?;
    let freshness = Freshness::at(sources, time);
    let destination =
        rows.first()
            .map(|row| row.destination.clone())
            .unwrap_or(if freshness.coverage_complete {
                WidgetDestination::Assignments
            } else {
                WidgetDestination::Sync
            });
    Ok(AssignmentContent { freshness, rows, destination })
}

pub fn project(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<Utc>,
) -> Result<WidgetPublication, RuleError> {
    let date = tokyo_date(now.fixed_offset());
    let start = at(&date, "00:00")?;
    let window = Window {
        start,
        end: start + Duration::days(COVERAGE_DAYS),
    };
    let course_freshness = course_sources(&school.freshness, window)?;
    let course_entries = course_entries(workspace, school, window, &course_freshness)?;
    let assignment_freshness = assignment_sources(workspace, &school.freshness, window)?;
    let assignment_entries = assignment_entries(workspace, window, &assignment_freshness)?;

    let contract = Contract {
        schema_version: SCHEMA_VERSION,
        locale: workspace.settings.locale.clone(),
        content_language: workspace.settings.language().code().into(),
        school_time_zone: SCHOOL_TIME_ZONE,
        coverage_start: window.start.to_utc(),
        coverage_end: window.end.to_utc(),
        terminal_content: TerminalContent {
            message_key: "widget.openToUpdate",
            destination: WidgetDestination::Sync,
        },
    };
    let content_hash = WidgetHashes {
        courses: hash(&contract, &course_freshness, &course_entries)?,
        assignments: hash(&contract, &assignment_freshness, &assignment_entries)?,
    };
    Ok(WidgetPublication {
        contract,
        generated_at: now,
        content_hash,
        course_freshness,
        assignment_freshness,
        course_entries,
        assignment_entries,
    })
}

/// The days a publication covers, from midnight to midnight in Japan.
#[derive(Clone, Copy)]
struct Window {
    start: DateTime<FixedOffset>,
    end: DateTime<FixedOffset>,
}

/// The reads the course widget's rows come from.
fn course_sources(freshness: &FreshnessRecords, window: Window) -> Result<Vec<Source>, RuleError> {
    let mut sources = vec![Source::read(freshness, Key::lms_enrolment(), Term::Current)];
    let first_year = academic_year_of(&tokyo_date(window.start))?;
    let last_year = academic_year_of(&tokyo_date(window.end - Duration::seconds(1)))?;
    for year in first_year..=last_year {
        for kind in ["calendar", "class-schedules", "exams"] {
            let key = reference_key(kind, FileScope::AcademicYear(year));
            sources.push(Source::read(freshness, key, Term::Current));
        }
    }
    Ok(sources)
}

/// The course widget's content at every moment it changes.
fn course_entries(
    workspace: &Workspace,
    school: &SchoolReads,
    window: Window,
    sources: &[Source],
) -> Result<Vec<Entry<CourseContent>>, RuleError> {
    let first = tokyo_date(window.start);
    let last = parse_civil_date(&first)? + Duration::days(COVERAGE_DAYS + LOOKAHEAD_DAYS - 1);
    let periods = teaching_periods(workspace)?;
    let days = calendar_between(workspace, school, &first, &last.to_string())?;
    let classes = days
        .iter()
        .map(|day| timed_classes(day, &periods))
        .collect::<Result<Vec<_>, _>>()?;

    let mut entries = Vec::new();
    for (day, days) in classes.windows(LOOKAHEAD_DAYS as usize + 1).enumerate() {
        let (today, following) = (&days[0], &days[1..]);
        let midnight = window.start + Duration::days(day as i64);
        let next_midnight = midnight + Duration::days(1);
        let times: BTreeSet<_> = std::iter::once(midnight)
            .chain(source_boundaries(sources))
            .chain(today.iter().flat_map(|row| [row.starts_at, row.ends_at]))
            .filter(|at| midnight <= *at && *at < next_midnight)
            .collect();
        for time in times {
            entry(&mut entries, time, course_content(time, today, following, sources));
        }
    }
    Ok(entries)
}

/// The reads the assignment widget's rows come from.
fn assignment_sources(
    workspace: &Workspace,
    freshness: &FreshnessRecords,
    window: Window,
) -> Result<Vec<Source>, RuleError> {
    let mut sources = vec![
        Source::read(freshness, Key::lms_enrolment(), Term::Current),
        Source::read(freshness, Key::lms_deadlines(), Term::Current),
    ];
    // With a fixed workspace, an open assignment can change group or age
    // out after the window starts. Time alone cannot add a new one.
    let shown = open_assignments(workspace, window.start)?;
    let courses: BTreeSet<_> = shown
        .iter()
        .filter_map(|item| rows::by_id(&workspace.assignments, &item.assignment_id))
        .filter_map(|row| row.lms_course_id)
        .collect();
    let current = current_lms_term(window.start.to_utc());
    for course in workspace.lms_courses.iter().map(StoredLmsCourse::from) {
        if !courses.contains(&course.id) {
            continue;
        }
        // Deadline reads can seed a task before its course detail has been read.
        let term = lms_course_term(&course, current);
        let source = Source::read(freshness, Key::lms_assignments(course.id), term);
        if source.fetched_at.is_some() {
            sources.push(source);
        }
    }
    Ok(sources)
}

/// The assignment widget's content at every moment it changes.
fn assignment_entries(
    workspace: &Workspace,
    window: Window,
    sources: &[Source],
) -> Result<Vec<Entry<AssignmentContent>>, RuleError> {
    let times: BTreeSet<_> = std::iter::once(window.start)
        .chain(assignment_boundaries(workspace))
        .chain(source_boundaries(sources))
        .filter(|time| window.start <= *time && *time < window.end)
        .collect();
    let mut entries = Vec::new();
    for time in times {
        entry(&mut entries, time, assignment_content(workspace, time, sources)?);
    }
    Ok(entries)
}
