//! Phone read models: what Today shows right now and the quarter's assignments
//! as rows. Core decides the phase, the hero and every list; which assignment
//! belongs to which group comes from the one task timeline (`tasks.rs`) that
//! desktop also renders, and the new items (`recent_items`) are the desktop
//! agenda's too. Shells render the fields in order and format countdowns from
//! the timestamps.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::schedule::calendar::{quarter_range, teaching_week};
use crate::schedule::course_scope::has_courses;
use crate::schedule::exams::{today_exams, ExamView};
use crate::schedule::occurrence::{AgendaOptions, Occurrence};
use crate::schedule::reminders::reminder_term;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::next_assignment_boundary;
use crate::school::lms::Submission;
use crate::text::locale::ContentLanguage;
pub use crate::views::assignment_board::DeadlineItem;
use crate::views::assignment_board::{deadline_item, open_assignments};
use crate::views::course_content::{kind_of, LessonItemKind};
use crate::views::timetable::{calendar_with, class_week_monday, DatedAgenda};
use crate::workspace::contracts::{Assignment, Material, Workspace};
use crate::workspace::dates::{at, jst, parse_civil_date, start_of_next_day, tokyo_date};
use crate::workspace::periods::{teaching_periods, TeachingPeriod};
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Classes the Today stack previews: the next one and two after it.
const UPCOMING_CLASSES: usize = 3;
pub const RECENT_DAYS: i64 = 3;
const RECENT_ITEMS: usize = 3;
/// In class: the newest material and the nearest open assignment.
const CLASS_ITEMS: usize = 1;
/// How far ahead Today looks for the next class day.
pub(crate) const LOOKAHEAD_DAYS: i64 = 21;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum TodayPhase {
    /// Classes today, none started yet.
    BeforeClasses,
    /// Between two classes today.
    BetweenClasses,
    InClass,
    /// Today's classes are over.
    AfterClasses,
    /// No class today (weekend, holiday, break or an empty day).
    NoClasses,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TodayClass {
    pub occurrence: Occurrence,
    /// Teaching periods the class spans, when its times match the period table.
    pub periods: Option<[u8; 2]>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub starts_at: DateTime<FixedOffset>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub ends_at: DateTime<FixedOffset>,
}

/// A day as a line to draw its classes on: from its first teaching period to
/// its last, further where a class starts earlier or ends later.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TodayDay {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub starts_at: DateTime<FixedOffset>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub ends_at: DateTime<FixedOffset>,
    /// In the order they start.
    pub classes: Vec<TodayClass>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct MaterialItem {
    pub material_id: String,
    pub course_id: String,
    pub course_title: Option<String>,
    pub color: Option<String>,
    pub title: String,
    /// What the item is, as the course page names it.
    pub kind: LessonItemKind,
    /// Where the material sits: its LMS section title, else the section's
    /// number as a lesson in the content language (第3回, Lesson 3).
    pub section_label: Option<String>,
    /// The address `open_material` opens, the same as the course page's
    /// `LessonItem.source`.
    pub url: String,
    /// When it was added or last changed for the student, where known.
    pub updated_at: Option<String>,
    pub added_today: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RecentItem {
    Grade(DeadlineItem),
    Material(MaterialItem),
}

/// Which list a `RecentItem` comes from, naming it to `MarkRecentSeen`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RecentKind {
    Grade,
    Material,
}

/// The `recentSeen` entry of one recent item.
pub fn recent_key(kind: RecentKind, id: &str) -> String {
    match kind {
        RecentKind::Grade => format!("grade:{id}"),
        RecentKind::Material => format!("material:{id}"),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TodayView {
    pub date: String,
    pub term: String,
    /// The Monday the class timetable opens on: this week's, or the coming
    /// week's on a weekend day this week does not show.
    pub timetable_monday: String,
    /// Enough course or assignment data to leave the first-load state.
    pub has_academic_records: bool,
    /// Week of the quarter, counted from its first day.
    pub teaching_week: Option<u32>,
    pub no_classes: bool,
    pub calendar_notice: Option<String>,
    pub phase: TodayPhase,
    /// The whole of today on one line, classes already over included.
    pub day: TodayDay,
    /// The class in progress.
    pub hero: Option<TodayClass>,
    /// The next classes after now and after the hero, today first and then
    /// the following class days, at most `UPCOMING_CLASSES`.
    pub upcoming: Vec<TodayClass>,
    pub upcoming_exams: Vec<ExamView>,
    /// In class: the current course's newest materials and open work.
    pub class_materials: Vec<MaterialItem>,
    pub class_assignments: Vec<DeadlineItem>,
    /// After classes: the nearest open deadline before midnight.
    pub deadline_hero: Option<DeadlineItem>,
    /// Grades and materials that changed recently and are still unopened,
    /// in every phase and even when `class_materials` shows them too.
    pub recent: Vec<RecentItem>,
    /// Remaining unopened items, in the same order, for inline expansion.
    pub more_recent: Vec<RecentItem>,
    /// When the phase or hero changes next; shells re-query then.
    pub next_boundary: Option<String>,
}

fn class(block: Occurrence, periods: &[TeachingPeriod]) -> Result<TodayClass, RuleError> {
    let starts_at = at(&block.date, &block.start_time)?;
    let ends_at = at(block.end_date.as_deref().unwrap_or(&block.date), &block.end_time)?;
    let first = periods
        .iter()
        .find(|row| row.start_time == block.start_time)
        .map(|row| row.periods[0]);
    let last = periods
        .iter()
        .find(|row| row.end_time == block.end_time)
        .map(|row| row.periods[1]);
    Ok(TodayClass {
        periods: first.zip(last).map(|(a, b)| [a, b]),
        starts_at,
        ends_at,
        occurrence: block,
    })
}

/// Classes that count for Today: courses and exams that are not cancelled.
pub fn classes_on(agenda: &[Occurrence]) -> Vec<Occurrence> {
    agenda
        .iter()
        .filter(|block| block.is_active_class())
        .cloned()
        .collect()
}

/// What is left to do across quarters, by deadline: the timeline's `today` groups.
fn open_deadlines(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
) -> Result<Vec<DeadlineItem>, RuleError> {
    let mut rows = open_assignments(workspace, now)?;
    // Dated rows by deadline, undated pinned rows last.
    rows.sort_by(|a, b| {
        a.due_at
            .is_none()
            .cmp(&b.due_at.is_none())
            .then_with(|| a.due_at.cmp(&b.due_at))
    });
    Ok(rows)
}

/// `classes` of `date` on the line its teaching periods span.
fn day_line(
    date: &str,
    periods: &[TeachingPeriod],
    classes: &[TodayClass],
) -> Result<TodayDay, RuleError> {
    let midnight = start_of_next_day(date)?;
    let first = periods.iter().map(|row| at(date, &row.start_time));
    let last = periods.iter().map(|row| at(date, &row.end_time));
    let starts = first.collect::<Result<Vec<_>, _>>()?;
    let ends = last.collect::<Result<Vec<_>, _>>()?;
    let starts_at = starts
        .into_iter()
        .chain(classes.iter().map(|class| class.starts_at))
        .min();
    let ends_at = ends
        .into_iter()
        .chain(classes.iter().map(|class| class.ends_at))
        .max();
    Ok(TodayDay {
        starts_at: starts_at.unwrap_or(midnight - Duration::days(1)),
        ends_at: ends_at.unwrap_or(midnight),
        classes: classes.to_vec(),
    })
}

/// The course part of Today, also used by the widget timeline.
pub(crate) struct ClassMoment {
    pub phase: TodayPhase,
    pub current: Option<TodayClass>,
    pub(crate) upcoming: Vec<TodayClass>,
    pub(crate) next_boundary: Option<DateTime<FixedOffset>>,
}

pub(crate) fn timed_classes(
    day: &DatedAgenda,
    periods: &[TeachingPeriod],
) -> Result<Vec<TodayClass>, RuleError> {
    classes_on(&day.occurrences)
        .into_iter()
        .map(|block| class(block, periods))
        .collect()
}

pub(crate) fn class_moment(
    now: DateTime<FixedOffset>,
    todays: &[TodayClass],
    later: &[Vec<TodayClass>],
) -> ClassMoment {
    let mut current = None;
    let mut upcoming = Vec::new();
    let mut started = false;
    for item in todays.iter().cloned() {
        if item.starts_at <= now {
            started = true;
            if now < item.ends_at && current.is_none() {
                current = Some(item);
            }
        } else {
            upcoming.push(item);
        }
    }
    let phase = if todays.is_empty() {
        TodayPhase::NoClasses
    } else if current.is_some() {
        TodayPhase::InClass
    } else if upcoming.is_empty() {
        TodayPhase::AfterClasses
    } else if started {
        TodayPhase::BetweenClasses
    } else {
        TodayPhase::BeforeClasses
    };
    // The stack runs on past today: the following class days fill it.
    for day in later {
        if upcoming.len() >= UPCOMING_CLASSES {
            break;
        }
        upcoming.extend(day.iter().cloned());
    }
    upcoming.truncate(UPCOMING_CLASSES);
    // An overlapping class can leave the upcoming list before the hero ends.
    let next_boundary = current
        .iter()
        .map(|item| item.ends_at)
        .chain(
            todays
                .iter()
                .filter(|item| item.starts_at > now)
                .map(|item| item.starts_at),
        )
        .min();
    ClassMoment {
        phase,
        current,
        upcoming,
        next_boundary,
    }
}

pub(crate) fn today_agenda_between(
    workspace: &Workspace,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<Vec<DatedAgenda>, RuleError> {
    let options = AgendaOptions {
        include_personal: true,
        include_cancelled_courses: false,
    };
    calendar_with(workspace, school, from, to, options)
}

pub(crate) fn today_view(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
) -> Result<TodayView, RuleError> {
    let now = now.with_timezone(&jst()?);
    let date = tokyo_date(now);
    let term = reminder_term(workspace);
    let periods = teaching_periods(workspace)?;
    let lookahead = (parse_civil_date(&date)? + Duration::days(LOOKAHEAD_DAYS)).to_string();
    let days = today_agenda_between(workspace, school, &date, &lookahead)?;
    let classes = days
        .iter()
        .map(|day| timed_classes(day, &periods))
        .collect::<Result<Vec<_>, _>>()?;
    let (today, later) = classes
        .split_first()
        .map_or((&[][..], &[][..]), |(first, rest)| (first.as_slice(), rest));
    let moment = class_moment(now, today, later);
    let exams = today_exams(workspace, school, now, &date)?;
    let open = open_deadlines(workspace, now)?;
    let midnight = start_of_next_day(&date)?;

    let in_class = moment.current.iter();
    let in_class: Vec<_> = in_class
        .flat_map(|class| class.occurrence.course_ids())
        .collect();
    let class_materials = class_materials(workspace, &in_class, &date);
    let class_assignments = open.iter().filter(|item| {
        let course = item.course_id.as_deref();
        course.is_some_and(|id| in_class.contains(&id)) && !item.overdue()
    });
    let class_assignments = class_assignments.take(CLASS_ITEMS).cloned().collect();
    let due_tonight = |item: &&DeadlineItem| {
        let due = item.due_at.as_deref();
        let due = due.and_then(|raw| DateTime::parse_from_rfc3339(raw).ok());
        !item.overdue() && due.is_some_and(|due| due < midnight)
    };
    let deadline_hero = open
        .iter()
        .find(|item| moment.phase == TodayPhase::AfterClasses && due_tonight(item));

    // Without a class left today, the day's end is the next change.
    let class_boundary = match moment.phase {
        TodayPhase::AfterClasses | TodayPhase::NoClasses => Some(midnight),
        _ => moment.next_boundary,
    };
    let next_boundary = class_boundary
        .into_iter()
        .chain(exams.iter().map(|(_, end)| *end))
        .chain(next_assignment_boundary(workspace, now))
        .min();
    let quarter = quarter_range(workspace, &term).ok().flatten();
    let (recent, more_recent) = recent_items(workspace, now, &date);
    Ok(TodayView {
        timetable_monday: class_week_monday(workspace, school, &date)?,
        term,
        has_academic_records: has_courses(workspace)
            || rows::visible(&workspace.assignments).next().is_some(),
        teaching_week: quarter
            .and_then(|range| teaching_week(&range, parse_civil_date(&date).ok()?)),
        no_classes: days.first().is_some_and(|day| day.no_classes),
        calendar_notice: days.first().and_then(|day| day.calendar_notice.clone()),
        phase: moment.phase,
        day: day_line(&date, &periods, today)?,
        class_materials,
        class_assignments,
        deadline_hero: deadline_hero.cloned(),
        hero: moment.current,
        upcoming: moment.upcoming,
        upcoming_exams: exams.into_iter().map(|(exam, _)| exam).collect(),
        recent,
        more_recent,
        next_boundary: next_boundary.map(|at| at.to_rfc3339()),
        date,
    })
}

/// The newest materials of the courses in class: the newest section first,
/// then the most recently changed row.
fn class_materials(workspace: &Workspace, courses: &[&str], date: &str) -> Vec<MaterialItem> {
    let rows = materials(workspace).filter(|row| courses.contains(&row.course_id.as_str()));
    let mut items: Vec<_> = rows
        .filter_map(|row| Some((row.section(), material_item(workspace, row, date)?)))
        .collect();
    items.sort_by(|(a_section, a), (b_section, b)| {
        b_section
            .cmp(a_section)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    let items = items.into_iter().map(|(_, item)| item);
    items.take(CLASS_ITEMS).collect()
}

/// When a row last had news for the student, in UTC so its text sorts and
/// compares as the time does. Its `updatedAt` does not say so: it moves with
/// every rewrite of the row, such as a link resolved by opening it. LMS dates
/// a material's file and its forum posts itself; what it does not date, a
/// module shown for the first time (`newAt`) or a grade found (`gradedAt`),
/// LMS ingest stamps when a read sees it.
fn material_news_at(row: &Material) -> Option<DateTime<Utc>> {
    let modified = row.modified;
    let modified = modified.and_then(|at| DateTime::from_timestamp(at, 0));
    let posts = row.forum_posts.iter().flatten();
    let posted = posts
        .filter_map(|post| utc(post.posted_at.as_deref()?))
        .max();
    let shown = row.new_at.as_deref().and_then(utc);
    shown.max(modified).max(posted)
}

/// `material_news_at` of a grade.
fn grade_news_at(row: &Assignment) -> Option<DateTime<Utc>> {
    utc(row.graded_at.as_deref()?)
}

fn utc(raw: &str) -> Option<DateTime<Utc>> {
    Some(DateTime::parse_from_rfc3339(raw).ok()?.to_utc())
}

/// The time of the news a recent item is shown for; seeing it records this
/// value.
pub fn recent_version(workspace: &Workspace, kind: RecentKind, id: &str) -> Option<String> {
    let at = match kind {
        RecentKind::Grade => {
            let mut rows = workspace.assignments.iter();
            grade_news_at(rows.find(|row| row.meta.id == id)?)
        }
        RecentKind::Material => {
            let mut rows = workspace.materials.iter();
            material_news_at(rows.find(|row| row.meta.id == id)?)
        }
    };
    at.map(|at| at.to_rfc3339())
}

fn material_item(workspace: &Workspace, row: &Material, date: &str) -> Option<MaterialItem> {
    let course = rows::by_id(&workspace.courses, &row.course_id);
    let updated_at = material_news_at(row);
    let numbered = || match (workspace.settings.language(), row.section()) {
        (ContentLanguage::Ja, number) => format!("第{number}回"),
        (ContentLanguage::En, number) => format!("Lesson {number}"),
    };
    Some(MaterialItem {
        material_id: row.meta.id.clone(),
        course_id: row.course_id.clone(),
        course_title: course.map(|course| course.title.clone()),
        color: course.map(|course| course.color.clone()),
        title: row.title.clone(),
        kind: kind_of(row.module.as_deref()),
        section_label: Some(row.section_title.clone().unwrap_or_else(numbered)),
        url: row.source_url()?.into(),
        added_today: updated_at.is_some_and(|at| tokyo_date(at.fixed_offset()) == date),
        updated_at: updated_at.map(|at| at.to_rfc3339()),
    })
}

/// Materials a student can open: visible LMS rows with an address, other
/// than assignments and quizzes (pages of their own) and labels (text
/// between items, read on the course page).
fn materials(workspace: &Workspace) -> impl Iterator<Item = &Material> {
    rows::visible(&workspace.materials)
        .filter(|row| row.visible != Some(false) && row.source_url().is_some())
        .filter(|row| !matches!(row.module.as_deref(), Some("assign" | "quiz" | "label")))
}

/// The first few of Today's new items, and the rest for the fold under them.
pub(super) fn recent_items(
    workspace: &Workspace,
    now: DateTime<FixedOffset>,
    date: &str,
) -> (Vec<RecentItem>, Vec<RecentItem>) {
    let mut items = unseen(workspace, now, date).into_iter().map(|row| row.item);
    (items.by_ref().take(RECENT_ITEMS).collect(), items.collect())
}

/// Every item that is new now, past the few Today shows: read all marks
/// them, so the list does not refill from the ones it held back.
pub fn unseen_recent(workspace: &Workspace, now: DateTime<FixedOffset>) -> Vec<(String, String)> {
    let unseen = unseen(workspace, now, &tokyo_date(now)).into_iter();
    unseen
        .map(|unseen| (unseen.key, unseen.at.to_rfc3339()))
        .collect()
}

/// A new recent item with its `recentSeen` key and the time of its news, which
/// is the version seeing it records.
struct Unseen {
    key: String,
    at: DateTime<Utc>,
    item: RecentItem,
}

/// The items with news of the last days the person has not seen, the newest
/// first.
fn unseen(workspace: &Workspace, now: DateTime<FixedOffset>, date: &str) -> Vec<Unseen> {
    let since = now - Duration::days(RECENT_DAYS);
    let is_new = |key: &str, at: DateTime<Utc>| {
        let seen = workspace
            .recent_seen
            .as_ref()
            .and_then(|seen| seen.get(key));
        at >= since && at <= now && seen != Some(&at.to_rfc3339())
    };

    let mut items = Vec::new();
    let assignments = rows::visible(&workspace.assignments);
    for row in assignments.filter(|row| row.submission == Some(Submission::Graded)) {
        let key = recent_key(RecentKind::Grade, &row.meta.id);
        let Some(at) = grade_news_at(row).filter(|at| is_new(&key, *at)) else {
            continue;
        };
        let item = deadline_item(workspace, row, now);
        if !item.hidden && item.grade.is_some() {
            items.push(Unseen {
                key,
                at,
                item: RecentItem::Grade(item),
            });
        }
    }
    for row in materials(workspace) {
        let key = recent_key(RecentKind::Material, &row.meta.id);
        let Some(at) = material_news_at(row).filter(|at| is_new(&key, *at)) else {
            continue;
        };
        if let Some(item) = material_item(workspace, row, date) {
            items.push(Unseen {
                key,
                at,
                item: RecentItem::Material(item),
            });
        }
    }
    items.sort_by_key(|unseen| std::cmp::Reverse(unseen.at));
    items
}
