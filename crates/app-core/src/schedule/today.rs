//! Phone read models: what Today shows right now and the quarter's assignments
//! as rows. Core decides the phase, the hero and every list; which assignment
//! belongs to which group comes from the one task timeline (`tasks.rs`) that
//! desktop also renders. Shells render the fields in order and format
//! countdowns from the timestamps.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::SchoolReads;
use chrono::{DateTime, Duration, FixedOffset, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::calendar::{quarter_range, teaching_week};
use super::course_content::{item_source, kind_of, LessonItemKind};
use super::reminders::reminder_term;
use super::tasks::{
    assignment_state, deadline_view, hand_in_availability, next_assignment_boundary, task_view,
    AssignmentGroups, AssignmentState, DeadlineState, HandInAvailability, TaskDeadlineView,
};
use super::{
    array, display_color, parse_civil_date, teaching_periods, text, tokyo_date, visible, DatedAgenda,
    ExamView, Occurrence, ScheduleError, TeachingPeriod,
};
use crate::locale::ContentLanguage;

/// Classes the Today stack previews: the next one and two after it.
const UPCOMING_CLASSES: usize = 3;
pub(crate) const RECENT_DAYS: i64 = 3;
const RECENT_ITEMS: usize = 3;
/// In class: the newest material and the nearest open assignment.
const CLASS_ITEMS: usize = 1;
/// How far ahead Today looks for the next class day.
pub(super) const LOOKAHEAD_DAYS: i64 = 21;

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
    pub submitted: bool,
    pub state: AssignmentState,
    pub hand_in_availability: HandInAvailability,
    pub hidden: bool,
    pub grade: Option<String>,
    pub source_url: Option<String>,
}

impl DeadlineItem {
    pub(super) fn overdue(&self) -> bool {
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
#[serde(rename_all = "camelCase")]
pub enum RecentKind {
    Grade,
    Material,
}

/// The `recentSeen` entry of one recent item.
pub(crate) fn recent_key(kind: RecentKind, id: &str) -> String {
    match kind {
        RecentKind::Grade => format!("grade:{id}"),
        RecentKind::Material => format!("material:{id}"),
    }
}

/// The `updatedAt` a recent item is shown for; seeing it records this value.
pub(crate) fn recent_version<'a>(
    workspace: &'a Value,
    kind: RecentKind,
    id: &str,
) -> Option<&'a str> {
    let field = match kind {
        RecentKind::Grade => "assignments",
        RecentKind::Material => "materials",
    };
    array(workspace, field)
        .iter()
        .find(|row| text(row, "id") == Some(id))
        .and_then(|row| text(row, "updatedAt"))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct TodayView {
    pub date: String,
    pub term: String,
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
    /// No classes: grades and materials that changed recently.
    pub recent: Vec<RecentItem>,
    /// When the phase or hero changes next; shells re-query then.
    pub next_boundary: Option<String>,
}

/// `AssignmentGroups` with each id resolved to its row.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DeadlineGroups {
    pub pinned: Vec<DeadlineItem>,
    pub due_this_week: Vec<DeadlineItem>,
    pub later: Vec<DeadlineItem>,
    pub undated: Vec<DeadlineItem>,
    pub past_recent: Vec<DeadlineItem>,
    pub past_earlier: Vec<DeadlineItem>,
    pub hidden: Vec<DeadlineItem>,
}

impl DeadlineGroups {
    pub(super) fn into_open(self) -> impl Iterator<Item = DeadlineItem> {
        [
            self.pinned,
            self.due_this_week,
            self.later,
            self.undated,
            self.past_recent,
        ]
        .into_iter()
        .flatten()
    }
}

/// The quarter's assignment timeline as rows: `today` is what is left to do,
/// `record` every assignment whatever its state (`TermTaskView`).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AssignmentBoard {
    pub term: String,
    pub today: DeadlineGroups,
    pub record: DeadlineGroups,
    /// The quarters whose record lists any assignment, newest first, the
    /// board's own among them: the ones すべて can switch to.
    pub record_terms: Vec<String>,
}

pub(super) fn jst() -> Result<FixedOffset, ScheduleError> {
    FixedOffset::east_opt(9 * 3600)
        .ok_or_else(|| ScheduleError::Compatibility("JST offset unavailable".into()))
}

pub(super) fn at(date: &str, time: &str) -> Result<DateTime<FixedOffset>, ScheduleError> {
    let invalid = || ScheduleError::Compatibility("schedule contains an invalid time".into());
    NaiveDateTime::parse_from_str(&format!("{date}T{time}"), "%Y-%m-%dT%H:%M")
        .map_err(|_| invalid())?
        .and_local_timezone(jst()?)
        .single()
        .ok_or_else(invalid)
}

pub(super) fn start_of_next_day(date: &str) -> Result<DateTime<FixedOffset>, ScheduleError> {
    let next = parse_civil_date(date)? + Duration::days(1);
    at(&next.to_string(), "00:00")
}

fn class(block: Occurrence, periods: &[TeachingPeriod]) -> Result<TodayClass, ScheduleError> {
    let starts_at = at(&block.date, &block.start_time)?;
    let ends_at = at(
        block.end_date.as_deref().unwrap_or(&block.date),
        &block.end_time,
    )?;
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
pub(crate) fn classes_on(agenda: &[Occurrence]) -> Vec<Occurrence> {
    agenda
        .iter()
        .filter(|block| block.is_active_class())
        .cloned()
        .collect()
}

pub(super) fn deadline_item(
    workspace: &Value,
    row: &Value,
    now: DateTime<FixedOffset>,
) -> Option<DeadlineItem> {
    let id = text(row, "id")?;
    let course_id = text(row, "courseId");
    let course = course_id.and_then(|id| super::visible_by_id(workspace, "courses", id));
    let deadline = text(row, "dueAt")
        .and_then(|raw| super::parse_timestamp(raw).ok())
        .map(|due| deadline_view(due, now));
    let state = assignment_state(row, now);
    Some(DeadlineItem {
        assignment_id: id.into(),
        course_id: course_id.map(str::to_owned),
        course_title: course.and_then(|c| text(c, "title")).map(str::to_owned),
        color: course.map(display_color),
        title: text(row, "title").unwrap_or_default().into(),
        due_at: deadline.as_ref().map(|deadline| deadline.at.clone()),
        deadline,
        pinned: row.get("pinned").and_then(Value::as_bool) == Some(true),
        submitted: state.is_submitted(),
        state,
        hand_in_availability: hand_in_availability(row, state),
        hidden: row.get("hidden").and_then(Value::as_bool) == Some(true),
        grade: text(row, "grade")
            .filter(|grade| !grade.trim().is_empty())
            .map(str::to_owned),
        source_url: text(row, "sourceUrl").map(str::to_owned),
    })
}

fn material_item(workspace: &Value, row: &Value, date: &str) -> Option<MaterialItem> {
    let course_id = text(row, "courseId")?;
    let course = super::visible_by_id(workspace, "courses", course_id);
    let updated_at = text(row, "updatedAt");
    Some(MaterialItem {
        material_id: text(row, "id")?.into(),
        course_id: course_id.into(),
        course_title: course.and_then(|c| text(c, "title")).map(str::to_owned),
        color: course.map(display_color),
        title: text(row, "title").unwrap_or_default().into(),
        kind: kind_of(text(row, "module")),
        section_label: text(row, "sectionTitle").map(str::to_owned).or_else(|| {
            let number = row
                .get("sectionNumber")
                .and_then(Value::as_i64)
                .or_else(|| row.get("session").and_then(Value::as_i64))?;
            Some(match ContentLanguage::of(workspace) {
                ContentLanguage::Ja => format!("第{number}回"),
                ContentLanguage::En => format!("Lesson {number}"),
            })
        }),
        url: item_source(row)?.into(),
        updated_at: updated_at.map(str::to_owned),
        added_today: updated_at
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|at| tokyo_date(at) == date),
    })
}

/// Materials a student can open: visible LMS rows with an address, other
/// than assignments and quizzes (pages of their own) and labels (text
/// between items, read on the course page).
fn materials(workspace: &Value) -> impl Iterator<Item = &Value> {
    array(workspace, "materials").iter().filter(|row| {
        visible(row)
            && row.get("visible").and_then(Value::as_bool) != Some(false)
            && !matches!(text(row, "module"), Some("assign" | "quiz" | "label"))
            && item_source(row).is_some()
    })
}

fn deadline_groups(
    workspace: &Value,
    groups: &AssignmentGroups,
    now: DateTime<FixedOffset>,
) -> DeadlineGroups {
    let rows = |ids: &[String]| -> Vec<DeadlineItem> {
        ids.iter()
            .filter_map(|id| super::visible_by_id(workspace, "assignments", id))
            .filter_map(|row| deadline_item(workspace, row, now))
            .collect()
    };
    DeadlineGroups {
        pinned: rows(&groups.pinned_ids),
        due_this_week: rows(&groups.due_this_week_ids),
        later: rows(&groups.later_ids),
        undated: rows(&groups.undated_ids),
        past_recent: rows(&groups.past_recent_ids),
        past_earlier: rows(&groups.past_earlier_ids),
        hidden: rows(&groups.hidden_ids),
    }
}

/// What is left to do this quarter, by deadline: the timeline's `today` groups.
fn open_deadlines(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<Vec<DeadlineItem>, ScheduleError> {
    let mut rows: Vec<_> = open_assignment_groups(workspace, now)?
        .into_open()
        .collect();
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
pub(super) struct ClassMoment {
    pub phase: TodayPhase,
    pub current: Option<TodayClass>,
    pub(crate) upcoming: Vec<TodayClass>,
    pub(crate) next_boundary: Option<DateTime<FixedOffset>>,
}

pub(super) fn timed_classes(
    day: &DatedAgenda,
    periods: &[TeachingPeriod],
) -> Result<Vec<TodayClass>, ScheduleError> {
    classes_on(&day.occurrences)
        .into_iter()
        .map(|block| class(block, periods))
        .collect()
}

pub(super) fn class_moment(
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

pub(super) fn today_agenda_between(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<Vec<DatedAgenda>, ScheduleError> {
    super::range::calendar_between_with_options(workspace, school, from, to, true, false)
}

pub(crate) fn today_view(
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
) -> Result<TodayView, ScheduleError> {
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
    let exams = super::exams::today_exams(workspace, school, now, &date)?;
    let exam_boundary = exams.iter().map(|(_, end)| *end).min();
    let open = open_deadlines(workspace, now)?;
    let due_before = |item: &DeadlineItem, limit: DateTime<FixedOffset>| {
        item.due_at
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|due| due < limit)
    };

    let mut view = TodayView {
        date: date.clone(),
        term,
        has_academic_records: super::course_scope::has_courses(workspace)
            || array(workspace, "assignments").iter().any(visible),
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
        recent: Vec::new(),
        next_boundary: None,
    };
    match phase {
        TodayPhase::BeforeClasses | TodayPhase::BetweenClasses => {}
        TodayPhase::InClass => {
            let hero = current.ok_or_else(|| {
                ScheduleError::Compatibility("in-class phase without a class".into())
            })?;
            let course_ids: Vec<String> = hero.occurrence.course_ids().map(str::to_owned).collect();
            let mut class_materials: Vec<_> = materials(workspace)
                .filter(|row| {
                    text(row, "courseId").is_some_and(|id| course_ids.iter().any(|own| own == id))
                })
                .filter_map(|row| {
                    let section = row
                        .get("sectionNumber")
                        .and_then(Value::as_i64)
                        .or_else(|| row.get("session").and_then(Value::as_i64));
                    Some((section, material_item(workspace, row, &date)?))
                })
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
            view.recent = recent(workspace, now, &date);
            next_boundary = Some(midnight);
        }
    }
    // A shown deadline leaves its list once it passes, so it is a boundary
    // too when it comes before the phase's own.
    let shown_due = view
        .class_assignments
        .iter()
        .chain(view.deadline_hero.as_ref())
        .filter_map(|item| item.due_at.as_deref())
        .filter_map(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .filter(|due| *due > now)
        .min();
    view.next_boundary = next_boundary
        .into_iter()
        .chain(shown_due)
        .chain(exam_boundary)
        .chain(next_assignment_boundary(workspace, now))
        .min()
        .map(|at| at.to_rfc3339());
    Ok(view)
}

/// Grades and materials changed within the last few days, newest first.
/// One opened since its last change (`recentSeen`) is no longer new.
fn recent(workspace: &Value, now: DateTime<FixedOffset>, date: &str) -> Vec<RecentItem> {
    unseen(workspace, now, date)
        .into_iter()
        .take(RECENT_ITEMS)
        .map(|unseen| unseen.item)
        .collect()
}

/// Every item that is new now, past the few Today shows: read all marks
/// them, so the list does not refill from the ones it held back.
pub(crate) fn unseen_recent(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Vec<(String, String)> {
    unseen(workspace, now, &tokyo_date(now))
        .into_iter()
        .map(|unseen| (unseen.key, unseen.version))
        .collect()
}

/// A new recent item with its `recentSeen` entry: the key and the
/// `updatedAt` seeing it records.
struct Unseen {
    key: String,
    version: String,
    item: RecentItem,
}

fn unseen(workspace: &Value, now: DateTime<FixedOffset>, date: &str) -> Vec<Unseen> {
    let since = now - Duration::days(RECENT_DAYS);
    let seen = workspace.get("recentSeen");
    let changed = |kind: RecentKind, row: &Value| {
        let raw = text(row, "updatedAt")?;
        let key = recent_key(kind, text(row, "id")?);
        if seen.and_then(|seen| seen.get(&key)).and_then(Value::as_str) == Some(raw) {
            return None;
        }
        DateTime::parse_from_rfc3339(raw)
            .ok()
            .filter(|at| *at >= since && *at <= now)
    };
    let entry = |kind: RecentKind, row: &Value, item: RecentItem| {
        Some(Unseen {
            key: recent_key(kind, text(row, "id")?),
            version: text(row, "updatedAt")?.to_owned(),
            item,
        })
    };
    let mut items: Vec<(DateTime<FixedOffset>, Unseen)> = array(workspace, "assignments")
        .iter()
        .filter(|row| visible(row) && text(row, "submission") == Some("graded"))
        .filter_map(|row| {
            let at = changed(RecentKind::Grade, row)?;
            let item = deadline_item(workspace, row, now)?;
            if item.hidden || item.grade.is_none() {
                return None;
            }
            Some((at, entry(RecentKind::Grade, row, RecentItem::Grade(item))?))
        })
        .collect();
    items.extend(materials(workspace).filter_map(|row| {
        let at = changed(RecentKind::Material, row)?;
        let item = RecentItem::Material(material_item(workspace, row, date)?);
        Some((at, entry(RecentKind::Material, row, item)?))
    }));
    items.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    items.into_iter().map(|(_, unseen)| unseen).collect()
}

pub(super) fn open_assignment_groups(
    workspace: &Value,
    now: DateTime<FixedOffset>,
) -> Result<DeadlineGroups, ScheduleError> {
    let term = reminder_term(workspace);
    let mut view = task_view(workspace, now)?;
    let groups = view.by_term.remove(&term).unwrap_or_default();
    Ok(deadline_groups(workspace, &groups.today, now))
}

pub(crate) fn assignment_board(
    workspace: &Value,
    now: DateTime<FixedOffset>,
    term: Option<String>,
) -> Result<AssignmentBoard, ScheduleError> {
    let now = now.with_timezone(&jst()?);
    let term = term.unwrap_or_else(|| reminder_term(workspace));
    let view = task_view(workspace, now)?;
    let groups = view.by_term.get(&term).cloned().unwrap_or_default();
    let mut record_terms: Vec<String> = view
        .by_term
        .iter()
        .filter(|(key, quarter)| **key == term || quarter.record.ids().next().is_some())
        .map(|(key, _)| key.clone())
        .collect();
    if !record_terms.contains(&term) {
        record_terms.push(term.clone());
    }
    record_terms.sort_by(|a, b| b.cmp(a));
    Ok(AssignmentBoard {
        today: deadline_groups(workspace, &groups.today, now),
        record: deadline_groups(workspace, &groups.record, now),
        record_terms,
        term,
    })
}
