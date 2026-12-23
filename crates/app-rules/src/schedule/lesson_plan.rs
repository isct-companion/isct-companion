//! Which lesson (第N回) each class of a course is, over the whole of the
//! course's quarters (slotledger `3eb157`).
//!
//! The class days are the weekly meetings on teaching days and the days the
//! person added, with holidays, replacement days, cancellations and moved
//! sessions applied, exams left out. Only days that take place are lessons;
//! a cancelled day or a holiday stays on the list, so the person can see and
//! change it. Lessons are counted in order from
//! anchors, each taking over from its own class: the quarter's first class
//! is the first lesson; a date the course's 授業計画 table gives a lesson
//! (第3回 10/16) places that lesson on the class of that day; a lesson the
//! person set for a class places it there. Every class after an anchor is
//! the next lesson, until the next anchor.
use crate::error::RuleError;
use crate::schedule::calendar::{calendar_state, quarter_range};
use crate::schedule::course_scope::course_terms;
use crate::schedule::exams::{marked_session_override, published_exam_views};
use crate::schedule::occurrence::{
    slot_rivals, AgendaOptions, CourseSessions, OccurrenceKind, SessionMark,
};
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{Course, ScheduleChange};
use crate::workspace::records::{text, visible};
use crate::workspace::rows;
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// A lesson the person set for a class, as the course stores it.
/// `SetLessonMarks` puts a list read from `CourseContent.marks` back.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LessonAnchor {
    /// The class's start (RFC 3339), as `ClassLesson.occurrence` gives it.
    pub occurrence: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub section_id: u64,
}

/// Why a class has its lesson.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum LessonSource {
    /// The person set it for this class.
    Marked,
    /// The course's 授業計画 table dates the lesson on this class's day.
    Plan,
    /// Counted on from the last class whose lesson is known, or from the
    /// quarter's first class.
    Counted,
}

/// Whether a class day takes place.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum ClassStatus {
    /// A weekly class that takes place.
    Class,
    /// A day the person added (`AddClassDate`).
    Added,
    /// A quiz (小テスト) held in class: a lesson.
    Quiz,
    /// An exam: not a lesson.
    Exam,
    /// Cancelled (休講): by the person or by the published schedule.
    Cancelled,
    /// The school calendar closes the day (a holiday or a day without
    /// classes); `ClassLesson.closed` names it.
    Closed,
}

impl ClassStatus {
    /// The day is a lesson: it counts in the course's lessons.
    pub(crate) fn takes_place(self) -> bool {
        matches!(self, Self::Class | Self::Added | Self::Quiz)
    }

    /// The class meets: an exam meets without being a lesson; a cancelled
    /// or closed day does not.
    pub(crate) fn meets(self) -> bool {
        !matches!(self, Self::Cancelled | Self::Closed)
    }

    /// The type the timetable's menu checks for the day: a closed day is a
    /// cancelled one, an added day a class.
    pub(crate) fn mark(self) -> SessionMark {
        match self {
            Self::Exam => SessionMark::Exam,
            Self::Quiz => SessionMark::Quiz,
            status if status.takes_place() => SessionMark::Class,
            _ => SessionMark::Cancelled,
        }
    }
}

/// One class day of the course and the lesson it is.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ClassLesson {
    /// The class's start (RFC 3339, JST): what `RecordLesson` and
    /// `RemoveLessonMark` name.
    pub occurrence: String,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    /// The lesson's LMS section, when the class has one: a class past the
    /// course's last lesson, or before any anchor in a course that does not
    /// number its lessons, has none.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub section_id: Option<u64>,
    /// The lesson's rail label (`LessonContent.label`).
    pub label: Option<String>,
    /// The label as a bare lesson number (`LessonContent.label_number`).
    pub label_number: Option<u32>,
    pub source: Option<LessonSource>,
    /// The class has begun.
    pub held: bool,
    pub status: ClassStatus,
    /// The day is a lesson (`ClassStatus::takes_place`): only such a day can
    /// be a lesson's class.
    pub takes_place: bool,
    /// The class meets; false for a cancelled or closed day.
    pub meets: bool,
    /// The type the day has, as the timetable's menu marks it.
    pub mark: SessionMark,
    /// In the class-days editor, the day differs from how it is saved.
    #[serde(default)]
    pub edited: bool,
    /// The sessions of the day (`Occurrence.key`): what `SetClassCancelled`
    /// names.
    pub keys: Vec<String>,
    /// The school calendar's name for a closed day.
    pub closed: Option<String>,
}

/// A class day as the timetable holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClassTime {
    pub date: String,
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    pub status: ClassStatus,
    pub keys: Vec<String>,
    pub(crate) closed: Option<String>,
}

impl ClassTime {
    /// `YYYY-MM-DDTHH:MM` in JST, which orders classes.
    fn local(&self) -> String {
        format!("{}T{}", self.date, self.start_time)
    }

    pub(crate) fn occurrence(&self) -> String {
        format!("{}:00+09:00", self.local())
    }
}

/// The course's class days over every quarter it belongs to, in order.
/// Blocks of one course that meet back to back on a day are one class. A
/// day cancelled outside the teaching weeks (the exam weeks) is not a class
/// day at all, unless the person cancelled it.
pub fn course_classes(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
) -> Result<Vec<ClassTime>, RuleError> {
    let Some(course) = rows::shown::<Course>(workspace, course_id) else {
        return Ok(Vec::new());
    };
    let cancelled_by_person: HashSet<String> = rows::all::<ScheduleChange>(workspace)
        .filter(|change| change.mark.as_deref() == Some("cancelled"))
        .map(|change| change.target_key)
        .collect();
    let mut classes: Vec<ClassTime> = Vec::new();
    for term in course_terms(workspace, &course) {
        let sessions = CourseSessions::new(workspace, &school.rooms, &term)?;
        let Some(range) = sessions.range.clone() else {
            continue;
        };
        let (Ok(from), Ok(to)) = (
            NaiveDate::parse_from_str(&range.from, "%Y-%m-%d"),
            NaiveDate::parse_from_str(&range.to, "%Y-%m-%d"),
        ) else {
            continue;
        };
        let published = published_exam_views(workspace, school, &term);
        for day in from.iter_days().take_while(|day| *day <= to) {
            let date = day.to_string();
            let options = AgendaOptions {
                include_personal: false,
                include_cancelled_courses: true,
            };
            for block in sessions.agenda_on(&date, &published, options)? {
                let Some(slot) = block
                    .course_slots()
                    .find(|slot| slot.course_id == course_id)
                else {
                    continue;
                };
                let cancelled = block.cancelled == Some(true);
                // `Occurrence.mark` is the session's state; whether the
                // person cancelled it is their stored mark.
                let by_person = cancelled_by_person.contains(&block.key);
                if cancelled && !by_person && range.outside_teaching(&date) {
                    continue;
                }
                let closed = (cancelled && !by_person)
                    .then(|| calendar_state(workspace, &date))
                    .flatten()
                    .filter(|row| {
                        matches!(text(row, "type"), Some("holiday" | "no-class" | "break"))
                    });
                let status = if closed.is_some() {
                    ClassStatus::Closed
                } else if cancelled {
                    ClassStatus::Cancelled
                } else if block.kind == OccurrenceKind::Exam {
                    // A quiz is held in class; an exam is not a lesson.
                    if block.quiz == Some(true) {
                        ClassStatus::Quiz
                    } else {
                        ClassStatus::Exam
                    }
                } else if block.key.contains("-extra-") {
                    ClassStatus::Added
                } else {
                    ClassStatus::Class
                };
                classes.push(ClassTime {
                    date: block.date.clone(),
                    start_time: slot.start_time.to_owned(),
                    end_time: slot.end_time.to_owned(),
                    status,
                    keys: vec![block.key.clone()],
                    closed: closed
                        .and_then(|row| text(&row, "label").map(str::to_owned))
                        .filter(|label| !label.is_empty()),
                });
            }
        }
    }
    classes.sort_by_key(ClassTime::local);
    let mut merged: Vec<ClassTime> = Vec::with_capacity(classes.len());
    for class in classes {
        match merged.last_mut() {
            Some(last)
                if last.date == class.date
                    && class.start_time <= last.end_time
                    && last.status == class.status =>
            {
                if class.end_time > last.end_time {
                    last.end_time = class.end_time;
                }
                last.keys.extend(class.keys);
            }
            _ => merged.push(class),
        }
    }
    Ok(merged)
}

/// Class-day changes the person is making but has not saved: the editor
/// previews them (`WorkspaceQuery::ClassDays`) and saves them at once
/// (`WorkspaceIntent::EditClassDays`). Undo saves the inverse.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ClassDayDraft {
    /// Sessions (`ClassLesson.keys`) and the type each takes, as the
    /// timetable's mark sets it.
    #[serde(default)]
    pub marks: Vec<DayMark>,
    /// Dates (`YYYY-MM-DD`) to add a class on.
    #[serde(default)]
    pub add: Vec<String>,
    /// Added dates to take away.
    #[serde(default)]
    pub remove: Vec<String>,
}

/// One change to the class-days draft, as the editor makes it; Core applies
/// it (`ClassDayDraft::edited`) and the preview carries the next draft.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClassDayEdit {
    /// Days (`ClassLesson.occurrence`) take one type.
    Mark {
        occurrences: Vec<String>,
        mark: SessionMark,
    },
    /// A tap: a lesson day is cancelled, any other day becomes a class.
    Toggle { occurrence: String },
    /// An added day is taken away.
    Remove { occurrence: String },
    /// A class is added on a date (`YYYY-MM-DD`).
    Add { date: String },
}

impl ClassDayDraft {
    /// The draft once `edit` is made. `current` are the class days the draft
    /// leaves, `saved` the ones without it: a day set back to how it is
    /// saved drops its change. A date outside `span` or with a class already
    /// is not added.
    pub(crate) fn edited(
        mut self,
        edit: &ClassDayEdit,
        current: &[ClassTime],
        saved: &[ClassTime],
        span: Option<&(String, String)>,
    ) -> Self {
        let day = |occurrence: &str| current.iter().find(|day| day.occurrence() == occurrence);
        let mark = |draft: &mut Self, day: &ClassTime, mark: SessionMark| {
            draft.marks.retain(|entry| !day.keys.contains(&entry.key));
            let before = saved
                .iter()
                .find(|saved| saved.occurrence() == day.occurrence())
                .map_or(SessionMark::Class, |saved| saved.status.mark());
            if mark != before {
                draft.marks.extend(day.keys.iter().map(|key| DayMark {
                    key: key.clone(),
                    mark,
                }));
            }
        };
        match edit {
            ClassDayEdit::Mark {
                occurrences,
                mark: to,
            } => {
                for day in occurrences.iter().filter_map(|occurrence| day(occurrence)) {
                    mark(&mut self, day, *to);
                }
            }
            ClassDayEdit::Toggle { occurrence } => {
                if let Some(day) = day(occurrence) {
                    let to = if day.status.takes_place() {
                        SessionMark::Cancelled
                    } else {
                        SessionMark::Class
                    };
                    mark(&mut self, day, to);
                }
            }
            ClassDayEdit::Remove { occurrence } => {
                if let Some(day) = day(occurrence) {
                    self.marks.retain(|entry| !day.keys.contains(&entry.key));
                    if let Some(index) = self.add.iter().position(|date| *date == day.date) {
                        self.add.remove(index);
                    } else if !self.remove.contains(&day.date) {
                        self.remove.push(day.date.clone());
                    }
                }
            }
            ClassDayEdit::Add { date } => {
                let inside = span.is_some_and(|(from, to)| from <= date && date <= to);
                let taken = current.iter().any(|day| day.date == *date);
                if inside && !taken {
                    match self.remove.iter().position(|removed| removed == date) {
                        Some(index) => {
                            self.remove.remove(index);
                        }
                        None => self.add.push(date.clone()),
                    }
                }
            }
        }
        self
    }
}

/// One session of a class day and the type it takes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DayMark {
    pub key: String,
    pub mark: SessionMark,
}

impl SessionMark {
    /// The value `MarkSession` and the stored record take.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Exam => "exam",
            Self::Quiz => "quiz",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Workspace fields a class day never reads.
const UNREAD_BY_CLASS_DAYS: &[&str] = &[
    "materials",
    "lmsCourses",
    "assignments",
    "assignmentMarks",
    "grades",
    "recentSeen",
];

/// The course's added dates once `draft` adds and takes some away, sorted.
pub fn drafted_extra_dates(course: &Course, draft: &ClassDayDraft) -> Vec<String> {
    let mut dates: Vec<String> = course
        .extra_classes()
        .iter()
        .filter(|date| !draft.remove.contains(date))
        .chain(&draft.add)
        .cloned()
        .collect();
    dates.sort();
    dates.dedup();
    dates
}

/// A copy of the workspace, without what class days never read, as it would
/// be with `draft` saved: the added dates first, so a draft can cancel a
/// date it adds, then each session's mark as the timetable sets it.
pub fn with_class_draft(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
) -> Result<Value, RuleError> {
    class_draft_preview(workspace, school, course_id, draft).map(|(preview, _)| preview)
}

/// The class sessions whose changes saving `draft` clears: those its marks
/// share a slot with (slotledger `kgtded`).
pub fn class_draft_clears(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
) -> Result<Vec<String>, RuleError> {
    class_draft_preview(workspace, school, course_id, draft).map(|(_, cleared)| cleared)
}

fn class_draft_preview(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
) -> Result<(Value, Vec<String>), RuleError> {
    let mut preview = class_day_copy(workspace);
    let dates = rows::shown::<Course>(workspace, course_id)
        .map(|course| drafted_extra_dates(&course, draft))
        .unwrap_or_default();
    if let Some(course) = preview
        .get_mut("courses")
        .and_then(Value::as_array_mut)
        .and_then(|courses| {
            courses
                .iter_mut()
                .find(|row| visible(row) && text(row, "id") == Some(course_id))
        })
    {
        if !course["overrides"].is_object() {
            course["overrides"] = json!({});
        }
        course["overrides"]["extraClasses"] = json!(dates);
    }
    let drafted: Vec<&str> = draft.marks.iter().map(|mark| mark.key.as_str()).collect();
    let mut cleared = Vec::new();
    for DayMark { key, mark } in &draft.marks {
        let row = marked_session_override(&preview, school, key, mark.as_str())?;
        for rival in put_session_change(&mut preview, school, key, row)? {
            if !drafted.contains(&rival.as_str()) && !cleared.contains(&rival) {
                cleared.push(rival);
            }
        }
    }
    Ok((preview, cleared))
}

/// The class sessions whose changes saving `row` as the change to the
/// session `key` clears (slotledger `kgtded`): the person's other changes in
/// the slot it holds then, whose sessions go back to what the school's
/// sources make of them.
pub fn slot_changes_cleared(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    row: Option<&Value>,
) -> Result<Vec<String>, RuleError> {
    put_session_change(&mut class_day_copy(workspace), school, key, row.cloned())
}

/// Puts `row` in `preview` as the change to the session `key`, takes out the
/// changes it clears and names them.
fn put_session_change(
    preview: &mut Value,
    school: &SchoolReads,
    key: &str,
    row: Option<Value>,
) -> Result<Vec<String>, RuleError> {
    replace_change(preview, key, row);
    let rivals = slot_rivals(preview, &school.rooms, key)?;
    for rival in &rivals {
        replace_change(preview, rival, None);
    }
    Ok(rivals)
}

fn replace_change(preview: &mut Value, key: &str, row: Option<Value>) {
    let overrides = preview["scheduleOverrides"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    preview["scheduleOverrides"] = overrides
        .into_iter()
        .filter(|row| !(visible(row) && text(row, "targetKey") == Some(key)))
        .chain(row)
        .collect();
}

/// The workspace without what class days never read, so previewing stays
/// cheap.
fn class_day_copy(workspace: &Value) -> Value {
    Value::Object(
        workspace
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(field, _)| !UNREAD_BY_CLASS_DAYS.contains(&field.as_str()))
            .map(|(field, value)| (field.clone(), value.clone()))
            .collect(),
    )
}

/// `draft` with each date it adds on which the course has a session of its
/// own that the school's calendar cancels (an exam week, a closed day)
/// marking that session as held instead (slotledger `kgtded`): the slot
/// keeps one session, and taking the mark away brings back the calendar's.
pub fn held_instead_of_added(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
    mut draft: ClassDayDraft,
) -> Result<ClassDayDraft, RuleError> {
    let Some(course) = rows::shown::<Course>(workspace, course_id) else {
        return Ok(draft);
    };
    let mut added = Vec::new();
    for date in std::mem::take(&mut draft.add) {
        let keys = calendar_cancelled(workspace, school, &course, &date)?;
        if keys.is_empty() {
            added.push(date);
            continue;
        }
        draft.marks.retain(|mark| !keys.contains(&mark.key));
        draft.marks.extend(keys.into_iter().map(|key| DayMark {
            key,
            mark: SessionMark::Class,
        }));
    }
    draft.add = added;
    Ok(draft)
}

/// The course's own class sessions on `date` that stand cancelled by the
/// school's sources alone.
fn calendar_cancelled(
    workspace: &Value,
    school: &SchoolReads,
    course: &Course,
    date: &str,
) -> Result<Vec<String>, RuleError> {
    let options = AgendaOptions {
        include_personal: false,
        include_cancelled_courses: true,
    };
    let mut keys = Vec::new();
    for term in course_terms(workspace, course) {
        let sessions = CourseSessions::new(workspace, &school.rooms, &term)?;
        let published = published_exam_views(workspace, school, &term);
        for block in sessions.agenda_on(date, &published, options)? {
            if block.kind == OccurrenceKind::Course
                && block.course_id.as_deref() == Some(course.meta.id.as_str())
                && block.cancelled == Some(true)
                && block.overridden != Some(true)
                && !keys.contains(&block.key)
            {
                keys.push(block.key);
            }
        }
    }
    Ok(keys)
}

/// Quick add: the first day after the course's last class day on which the
/// course meets in a usual week, inside its quarters and not on the list yet.
pub(crate) fn next_class_date(
    workspace: &Value,
    course_id: &str,
    classes: &[ClassLesson],
    span: Option<&(String, String)>,
) -> Option<String> {
    let course = rows::shown::<Course>(workspace, course_id)?;
    let meets_on = |weekday: u32| {
        let mut days = course.meetings.iter().flat_map(|meeting| &meeting.days);
        days.any(|day| u32::from(*day) == weekday)
    };
    let (_, to) = span?;
    let to = NaiveDate::parse_from_str(to, "%Y-%m-%d").ok()?;
    let last = NaiveDate::parse_from_str(&classes.last()?.date, "%Y-%m-%d").ok()?;
    last.iter_days()
        .skip(1)
        .take_while(|day| *day <= to)
        .find(|day| {
            // Meetings number Monday 1 … Sunday 7.
            meets_on(day.weekday().number_from_monday())
                && !classes.iter().any(|class| class.date == day.to_string())
        })
        .map(|day| day.to_string())
}

/// The first and last day of the course's quarters (`YYYY-MM-DD`): where a
/// class date can be added.
pub fn class_day_span(
    workspace: &Value,
    course_id: &str,
) -> Result<Option<(String, String)>, RuleError> {
    let Some(course) = rows::shown::<Course>(workspace, course_id) else {
        return Ok(None);
    };
    let mut span: Option<(String, String)> = None;
    for term in course_terms(workspace, &course) {
        let Some(range) = quarter_range(workspace, &term)? else {
            continue;
        };
        span = Some(match span {
            Some((from, to)) => (from.min(range.from.clone()), to.max(range.to.clone())),
            None => (range.from.clone(), range.to.clone()),
        });
    }
    Ok(span)
}

/// A lesson of the rail, as alignment reads it.
/// A rail label that is only digits is a lesson of the course's own count
/// (`rail_labels`), or a section known by its number.
pub(crate) fn label_number(label: &str) -> Option<u32> {
    (!label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| label.parse().ok())
        .flatten()
}

pub(crate) struct RailLesson<'a> {
    pub(crate) section_id: Option<u64>,
    pub(crate) label: &'a str,
}

/// Where lessons are counted from: a class time and the rail lesson there.
struct Anchor {
    local: String,
    rail: usize,
    /// Which anchor wins at one time: the quarter's start, then the 授業計画
    /// table, then the person's marks, later ones over earlier.
    rank: usize,
    source: LessonSource,
}

/// `YYYY-MM-DDTHH:MM` in JST of an RFC 3339 time.
fn jst_local(value: &str) -> Option<String> {
    let jst = FixedOffset::east_opt(9 * 3600)?;
    Some(
        DateTime::parse_from_rfc3339(value)
            .ok()?
            .with_timezone(&jst)
            .format("%Y-%m-%dT%H:%M")
            .to_string(),
    )
}

/// Each class's lesson. `counts_from_start` says the rail numbers its
/// lessons, so the quarter's first class is the first lesson; `plan` gives
/// rail lessons the 授業計画 table dates (rail index, month, day).
pub(crate) fn align(
    classes: &[ClassTime],
    rail: &[RailLesson<'_>],
    marks: &[LessonAnchor],
    plan: &[(usize, u32, u32)],
    counts_from_start: bool,
    now: DateTime<FixedOffset>,
) -> Vec<ClassLesson> {
    let now_local = jst_local(&now.to_rfc3339()).unwrap_or_default();
    // Only days that take place are lessons.
    let held: Vec<&ClassTime> = classes
        .iter()
        .filter(|class| class.status.takes_place())
        .collect();
    let mut anchors = Vec::new();
    if let Some(first) = held
        .first()
        .filter(|_| counts_from_start && !rail.is_empty())
    {
        anchors.push(Anchor {
            local: first.local(),
            rail: 0,
            rank: 0,
            source: LessonSource::Counted,
        });
    }
    for &(rail_index, month, day) in plan {
        // The first class on that day of the year, in whichever year the
        // course's quarters fall.
        if let Some(class) = held.iter().find(|class| {
            NaiveDate::parse_from_str(&class.date, "%Y-%m-%d")
                .is_ok_and(|date| date.month() == month && date.day() == day)
        }) {
            anchors.push(Anchor {
                local: class.local(),
                rail: rail_index,
                rank: 1,
                source: LessonSource::Plan,
            });
        }
    }
    for (index, mark) in marks.iter().enumerate() {
        let Some(rail_index) = rail
            .iter()
            .position(|lesson| lesson.section_id == Some(mark.section_id))
        else {
            continue;
        };
        let Some(local) = jst_local(&mark.occurrence) else {
            continue;
        };
        anchors.push(Anchor {
            local,
            rail: rail_index,
            rank: 2 + index,
            source: LessonSource::Marked,
        });
    }
    classes
        .iter()
        .map(|class| {
            let local = class.local();
            let anchor = anchors
                .iter()
                .filter(|anchor| anchor.local <= local)
                .max_by(|a, b| a.local.cmp(&b.local).then(a.rank.cmp(&b.rank)));
            let lesson = anchor
                .filter(|_| class.status.takes_place())
                .and_then(|anchor| {
                    // Classes after the anchor's time up to this one; a class at
                    // the anchor's time is the anchor's lesson.
                    let after = held
                        .iter()
                        .filter(|other| {
                            let other = other.local();
                            anchor.local < other && other <= local
                        })
                        .count();
                    let source = if anchor.local == local {
                        anchor.source
                    } else {
                        LessonSource::Counted
                    };
                    Some((rail.get(anchor.rail + after)?, source))
                });
            ClassLesson {
                occurrence: class.occurrence(),
                date: class.date.clone(),
                start_time: class.start_time.clone(),
                end_time: class.end_time.clone(),
                section_id: lesson.and_then(|(lesson, _)| lesson.section_id),
                label: lesson.map(|(lesson, _)| lesson.label.to_owned()),
                label_number: lesson.and_then(|(lesson, _)| label_number(lesson.label)),
                source: lesson.map(|(_, source)| source),
                held: local <= now_local,
                status: class.status,
                takes_place: class.status.takes_place(),
                meets: class.status.meets(),
                mark: class.status.mark(),
                edited: false,
                keys: class.keys.clone(),
                closed: class.closed.clone(),
            }
        })
        .collect()
}

/// The marks a course stores (`overrides.lessonLog`), in the order set.
pub fn stored_marks(course: &Course) -> Vec<LessonAnchor> {
    let overrides = course.overrides.as_ref();
    overrides
        .and_then(|overrides| overrides.lesson_log.as_ref())
        .into_iter()
        .flatten()
        .map(|mark| LessonAnchor {
            occurrence: mark.occurrence.clone(),
            section_id: mark.section_id,
        })
        .collect()
}

/// The class a "this class" mark is recorded against: the one in progress or
/// held earlier today, else the next one, else the last.
pub(crate) fn class_at(classes: &[ClassLesson], today: &str) -> Option<usize> {
    let runs = |class: &ClassLesson| class.status.takes_place();
    let last_held = classes.iter().rposition(|class| runs(class) && class.held);
    last_held
        .filter(|&index| classes[index].date == today)
        .or_else(|| classes.iter().position(|class| runs(class) && !class.held))
        .or(last_held)
}

/// Whether two RFC 3339 times name the same class.
pub fn same_class(a: &str, b: &str) -> bool {
    a == b || jst_local(a).is_some_and(|a| Some(a) == jst_local(b))
}
