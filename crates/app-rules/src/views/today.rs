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
use crate::schedule::occurrence::Occurrence;
use crate::schedule::reminders::reminder_term;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::tasks::{
    assignment_state, deadline_view, hand_in_availability, next_assignment_boundary,
    shows_when_pinned, AssignmentState, DeadlineState, HandInAvailability, TaskDeadlineView,
};
use crate::school::lms::Submission;
use crate::text::locale::ContentLanguage;
use crate::views::assignment_board::open_assignments;
use crate::views::course_content::{kind_of, LessonItemKind};
use crate::views::timetable::{calendar_between_with_options, class_week_monday, DatedAgenda};
use crate::workspace::contracts::{Assignment, Course, Material, Workspace};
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DeadlineItem {
    pub assignment_id: String,
    pub course_id: Option<String>,
    pub course_title: Option<String>,
    pub color: Option<String>,
    pub title: String,
    pub due_at: Option<String>,
    pub deadline: Option<TaskDeadlineView>,
    pub pinned: bool,
    /// Whether a swipe or menu may pin or unpin it: pinning it would show it
    /// in a pinned group (hidden work shows in none), or it is pinned already.
    pub pin_offered: bool,
    /// Handed in, graded or marked done.
    pub finished: bool,
    /// Whether a menu may mark it done, or take the mark back.
    pub done_offered: bool,
    pub state: AssignmentState,
    pub hand_in_availability: HandInAvailability,
    pub hidden: bool,
    pub grade: Option<String>,
    pub source_url: Option<String>,
}

impl DeadlineItem {
    pub(crate) fn overdue(&self) -> bool {
        self.deadline
            .as_ref()
            .is_some_and(|deadline| deadline.state == DeadlineState::Overdue)
    }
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

pub(crate) fn deadline_item(
    workspace: &Workspace,
    row: &Assignment,
    now: DateTime<FixedOffset>,
) -> DeadlineItem {
    let course = rows::by_id(&workspace.courses, &row.course_id);
    deadline_item_with_course(row, course, now)
}

pub(crate) fn deadline_item_with_course(
    row: &Assignment,
    course: Option<&Course>,
    now: DateTime<FixedOffset>,
) -> DeadlineItem {
    let due = crate::schedule::tasks::due_at(row);
    let deadline = due.map(|due| deadline_view(due, now));
    let state = assignment_state(row, now);
    let pinned = row.pinned == Some(true);
    let hidden = row.hidden == Some(true);
    DeadlineItem {
        assignment_id: row.meta.id.clone(),
        course_id: Some(row.course_id.clone()),
        course_title: course.map(|course| course.title.clone()),
        color: course.map(|course| course.color.clone()),
        title: row.title.clone(),
        due_at: deadline.as_ref().map(|deadline| deadline.at.clone()),
        deadline,
        pinned,
        pin_offered: pinned || (!hidden && shows_when_pinned(state.is_finished(), due, now)),
        finished: state.is_finished(),
        done_offered: state.done_offered(),
        state,
        hand_in_availability: hand_in_availability(row, state),
        hidden,
        grade: row.grade.clone().filter(|grade| !grade.trim().is_empty()),
        source_url: row.source_url.clone(),
    }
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
    calendar_between_with_options(workspace, school, from, to, true, false)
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
    let (no_classes, calendar_notice) = days
        .first()
        .map(|day| (day.no_classes, day.calendar_notice.clone()))
        .unwrap_or_default();
    let teaching_week = quarter_range(workspace, &term)
        .ok()
        .flatten()
        .and_then(|range| teaching_week(&range, parse_civil_date(&date).ok()?));

    let classes = days
        .iter()
        .map(|day| timed_classes(day, &periods))
        .collect::<Result<Vec<_>, _>>()?;
    let (today, later) = classes
        .split_first()
        .map_or((&[][..], &[][..]), |(first, rest)| (first.as_slice(), rest));
    let ClassMoment {
        phase,
        current,
        upcoming,
        mut next_boundary,
    } = class_moment(now, today, later);
    let midnight = start_of_next_day(&date)?;
    let exams = today_exams(workspace, school, now, &date)?;
    let exam_boundary = exams.iter().map(|(_, end)| *end).min();
    let open = open_deadlines(workspace, now)?;
    let due_before = |item: &DeadlineItem, limit: DateTime<FixedOffset>| {
        item.due_at
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|due| due < limit)
    };

    let (recent, more_recent) = recent_items(workspace, now, &date);
    let mut view = TodayView {
        timetable_monday: class_week_monday(workspace, school, &date)?,
        date: date.clone(),
        term,
        has_academic_records: has_courses(workspace)
            || rows::visible(&workspace.assignments).next().is_some(),
        teaching_week,
        no_classes,
        calendar_notice,
        phase,
        hero: None,
        upcoming,
        upcoming_exams: exams.into_iter().map(|(exam, _)| exam).collect(),
        class_materials: Vec::new(),
        class_assignments: Vec::new(),
        deadline_hero: None,
        recent,
        more_recent,
        next_boundary: None,
    };
    match phase {
        TodayPhase::BeforeClasses | TodayPhase::BetweenClasses => {}
        TodayPhase::InClass => {
            let hero = current
                .ok_or_else(|| RuleError::Compatibility("in-class phase without a class".into()))?;
            let course_ids: Vec<String> = hero.occurrence.course_ids().map(str::to_owned).collect();
            let mut class_materials: Vec<_> = materials(workspace)
                .filter(|row| course_ids.contains(&row.course_id))
                .filter_map(|row| Some((row.section(), material_item(workspace, row, &date)?)))
                .collect();
            // Newest section first, then the most recently changed row.
            class_materials.sort_by(|(a_section, a), (b_section, b)| {
                b_section
                    .cmp(a_section)
                    .then_with(|| b.updated_at.cmp(&a.updated_at))
            });
            view.class_materials = class_materials
                .into_iter()
                .map(|(_, item)| item)
                .take(CLASS_ITEMS)
                .collect();
            view.class_assignments = open
                .into_iter()
                .filter(|item| {
                    item.course_id
                        .as_ref()
                        .is_some_and(|id| course_ids.contains(id))
                        && !item.overdue()
                })
                .take(CLASS_ITEMS)
                .collect();
            view.hero = Some(hero);
        }
        TodayPhase::AfterClasses => {
            view.deadline_hero = open
                .into_iter()
                .find(|item| !item.overdue() && due_before(item, midnight));
            next_boundary = Some(midnight);
        }
        TodayPhase::NoClasses => {
            next_boundary = Some(midnight);
        }
    }
    view.next_boundary = next_boundary
        .into_iter()
        .chain(exam_boundary)
        .chain(next_assignment_boundary(workspace, now))
        .min()
        .map(|at| at.to_rfc3339());
    Ok(view)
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
    unseen(workspace, now, &tokyo_date(now))
        .into_iter()
        .map(|unseen| (unseen.key, unseen.version))
        .collect()
}

/// A new recent item with its `recentSeen` key and version.
struct Unseen {
    key: String,
    version: String,
    item: RecentItem,
}

fn unseen(workspace: &Workspace, now: DateTime<FixedOffset>, date: &str) -> Vec<Unseen> {
    let since = now - Duration::days(RECENT_DAYS);
    let seen = workspace.recent_seen.as_ref();
    let changed = |kind: RecentKind, id: &str, at: Option<DateTime<Utc>>| {
        let at = at.filter(|at| *at >= since && *at <= now)?;
        let key = recent_key(kind, id);
        let version = at.to_rfc3339();
        (seen.and_then(|seen| seen.get(&key)) != Some(&version)).then_some((at, key, version))
    };
    let mut items: Vec<(DateTime<Utc>, Unseen)> = rows::visible(&workspace.assignments)
        .filter(|row| row.submission == Some(Submission::Graded))
        .filter_map(|row| {
            let (at, key, version) = changed(RecentKind::Grade, &row.meta.id, grade_news_at(row))?;
            let item = deadline_item(workspace, row, now);
            if item.hidden || item.grade.is_none() {
                return None;
            }
            let item = RecentItem::Grade(item);
            Some((at, Unseen { key, version, item }))
        })
        .collect();
    items.extend(materials(workspace).filter_map(|row| {
        let news_at = material_news_at(row);
        let (at, key, version) = changed(RecentKind::Material, &row.meta.id, news_at)?;
        let item = RecentItem::Material(material_item(workspace, row, date)?);
        Some((at, Unseen { key, version, item }))
    }));
    items.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    items.into_iter().map(|(_, unseen)| unseen).collect()
}
