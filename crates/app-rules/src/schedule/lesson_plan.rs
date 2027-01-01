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
use crate::schedule::calendar::{calendar_state, quarter_range, CalendarState, QuarterRange};
use crate::schedule::course_scope::course_terms;
use crate::schedule::occurrence::{
    class_days_write, AgendaOptions, CourseSessions, Occurrence, OccurrenceKind, SessionMark,
};
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::session_diff::record_row;
use crate::workspace::contracts::{Course, Workspace};
use crate::workspace::rows;
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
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
    fn of(block: &Occurrence, closed: bool) -> Self {
        if closed {
            Self::Closed
        } else if block.cancelled == Some(true) {
            Self::Cancelled
        } else if block.kind == OccurrenceKind::Exam {
            // A quiz is held in class; an exam is not a lesson.
            if block.quiz == Some(true) {
                Self::Quiz
            } else {
                Self::Exam
            }
        } else if block.key.contains("-extra-") {
            Self::Added
        } else {
            Self::Class
        }
    }

    /// The day is a lesson: it counts in the course's lessons.
    pub fn takes_place(self) -> bool {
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
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
) -> Result<Vec<ClassTime>, RuleError> {
    let Some(course) = rows::by_id(&workspace.courses, course_id) else {
        return Ok(Vec::new());
    };
    let mut classes: Vec<ClassTime> = Vec::new();
    for term in course_terms(workspace, course) {
        let sessions = CourseSessions::for_term(workspace, school, &term)?;
        let Some(range) = sessions.range.clone() else {
            continue;
        };
        let (Some(from), Some(to)) = (day(&range.from), day(&range.to)) else {
            continue;
        };
        for date in from.iter_days().take_while(|day| *day <= to) {
            classes.extend(day_classes(&sessions, &range, course_id, &date.to_string())?);
        }
    }
    classes.sort_by_key(ClassTime::local);
    Ok(joined_classes(classes))
}

/// `YYYY-MM-DD` as a day.
fn day(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// The course's class days on `date`, one per block.
fn day_classes(
    sessions: &CourseSessions<'_>,
    range: &QuarterRange,
    course_id: &str,
    date: &str,
) -> Result<Vec<ClassTime>, RuleError> {
    let options = AgendaOptions {
        include_personal: false,
        include_cancelled_courses: true,
    };
    let cancelled_by_person = sessions.cancelled_by_person(date)?;
    let mut classes = Vec::new();
    for block in sessions.agenda_on(date, options)? {
        let mut slots = block.course_slots();
        let Some(slot) = slots.find(|slot| slot.course_id == course_id) else {
            continue;
        };
        // `Occurrence.mark` is the session's state; whether the
        // person cancelled it is their stored mark.
        let cancelled_for_all =
            block.cancelled == Some(true) && !cancelled_by_person.contains(&block.key);
        if cancelled_for_all && range.outside_teaching(date) {
            continue;
        }
        let day = cancelled_for_all.then(|| calendar_state(sessions.workspace(), date));
        let closed = day.flatten().filter(CalendarState::is_closed);
        let label = closed.as_ref().map(|day| day.label().to_owned());
        classes.push(ClassTime {
            date: block.date.clone(),
            start_time: slot.start_time.to_owned(),
            end_time: slot.end_time.to_owned(),
            status: ClassStatus::of(&block, closed.is_some()),
            keys: vec![block.key.clone()],
            closed: label.filter(|label| !label.is_empty()),
        });
    }
    Ok(classes)
}

/// Blocks that meet back to back on a day, joined to one class.
fn joined_classes(classes: Vec<ClassTime>) -> Vec<ClassTime> {
    let mut joined: Vec<ClassTime> = Vec::with_capacity(classes.len());
    for class in classes {
        match joined.last_mut() {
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
            _ => joined.push(class),
        }
    }
    joined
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
        match edit {
            ClassDayEdit::Mark { occurrences, mark: to } => {
                for day in occurrences.iter().filter_map(|occurrence| day(occurrence)) {
                    self.mark_day(day, *to, saved);
                }
            }
            ClassDayEdit::Toggle { occurrence } => {
                if let Some(day) = day(occurrence) {
                    let to = if day.status.takes_place() {
                        SessionMark::Cancelled
                    } else {
                        SessionMark::Class
                    };
                    self.mark_day(day, to, saved);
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

    fn mark_day(&mut self, day: &ClassTime, mark: SessionMark, saved: &[ClassTime]) {
        self.marks.retain(|entry| !day.keys.contains(&entry.key));
        let mut saved = saved.iter();
        let before = saved.find(|saved| saved.occurrence() == day.occurrence());
        if mark != before.map_or(SessionMark::Class, |saved| saved.status.mark()) {
            let keys = day.keys.iter().cloned();
            self.marks.extend(keys.map(|key| DayMark { key, mark }));
        }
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

/// A copy of the workspace, without what class days never read, as it would
/// be with `draft` saved: the course's session records as the draft leaves
/// them (`occurrence::class_days_write`, the same write saving makes).
pub fn with_class_draft(
    workspace: &Workspace,
    school: &SchoolReads,
    course_id: &str,
    draft: &ClassDayDraft,
) -> Result<Workspace, RuleError> {
    let done = class_days_write(workspace, school, course_id, draft)?;
    let others = workspace.session_records.iter();
    let others = others.filter(|row| row.course_id != course_id).cloned();
    let drafted = done.after.records().iter();
    let drafted = drafted.map(|(id, record)| record_row(course_id, id, record));
    let session_records = others.map(Ok).chain(drafted).collect::<Result<_, _>>()?;
    Ok(Workspace {
        session_records,
        ..without_unread(workspace)
    })
}

/// A copy without the course contents, the school's records and the session
/// changes, so previewing stays cheap.
fn without_unread(workspace: &Workspace) -> Workspace {
    Workspace {
        courses: workspace.courses.clone(),
        memberships: workspace.memberships.clone(),
        events: workspace.events.clone(),
        plan_items: workspace.plan_items.clone(),
        exceptions: workspace.exceptions.clone(),
        intensive_schedules: workspace.intensive_schedules.clone(),
        academic_calendar: workspace.academic_calendar.clone(),
        important_dates: workspace.important_dates.clone(),
        class_schedules: workspace.class_schedules.clone(),
        schedule_overrides: workspace.schedule_overrides.clone(),
        registrations: workspace.registrations.clone(),
        subscriptions: workspace.subscriptions.clone(),
        ..workspace.without_records()
    }
}

/// Quick add: the first day after the course's last class day on which the
/// course meets in a usual week, inside its quarters and not on the list yet.
pub(crate) fn next_class_date(
    workspace: &Workspace,
    course_id: &str,
    classes: &[ClassLesson],
    span: Option<&(String, String)>,
) -> Option<String> {
    let course = rows::by_id(&workspace.courses, course_id)?;
    let meets_on = |weekday: u32| {
        let mut days = course.meetings.iter().flat_map(|meeting| &meeting.days);
        days.any(|day| u32::from(*day) == weekday)
    };
    let (_, to) = span?;
    let to = day(to)?;
    let last = day(&classes.last()?.date)?;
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
    workspace: &Workspace,
    course_id: &str,
) -> Result<Option<(String, String)>, RuleError> {
    let Some(course) = rows::by_id(&workspace.courses, course_id) else {
        return Ok(None);
    };
    let mut span: Option<(String, String)> = None;
    for term in course_terms(workspace, course) {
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

/// A rail label that is only digits is a lesson of the course's own count
/// (`rail_labels`), or a section known by its number.
pub(crate) fn label_number(label: &str) -> Option<u32> {
    (!label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| label.parse().ok())
        .flatten()
}

/// `YYYY-MM-DDTHH:MM` in JST of an RFC 3339 time.
fn jst_local(value: &str) -> Option<String> {
    let jst = FixedOffset::east_opt(9 * 3600)?;
    let at = DateTime::parse_from_rfc3339(value).ok()?;
    Some(at.with_timezone(&jst).format("%Y-%m-%dT%H:%M").to_string())
}

/// The lessons a course's classes are counted along.
pub(crate) struct LessonRail<'a> {
    pub(crate) lessons: Vec<RailLesson<'a>>,
    /// The days the 授業計画 table gives lessons.
    pub(crate) plan: Vec<PlannedLesson>,
    /// The rail numbers its lessons, so the quarter's first class is the
    /// first lesson.
    pub(crate) counts_from_start: bool,
}

/// A lesson of the rail, as alignment reads it.
pub(crate) struct RailLesson<'a> {
    pub(crate) section_id: Option<u64>,
    pub(crate) label: &'a str,
}

/// The lesson at `rail` on the rail, dated by month and day.
pub(crate) struct PlannedLesson {
    pub(crate) rail: usize,
    pub(crate) month: u32,
    pub(crate) day: u32,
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

impl LessonRail<'_> {
    /// Each class's lesson. `marks` are those the person set.
    pub(crate) fn align(
        &self,
        classes: &[ClassTime],
        marks: &[LessonAnchor],
        now: DateTime<FixedOffset>,
    ) -> Vec<ClassLesson> {
        let now = jst_local(&now.to_rfc3339()).unwrap_or_default();
        // Only days that take place are lessons.
        let days = classes.iter().filter(|class| class.status.takes_place());
        let held: Vec<&ClassTime> = days.collect();
        let anchors = self.anchors(&held, marks);

        let numbered = classes.iter().map(|class| {
            let local = class.local();
            let lesson = self.lesson_of(class, &held, &anchors);
            ClassLesson {
                occurrence: class.occurrence(),
                date: class.date.clone(),
                start_time: class.start_time.clone(),
                end_time: class.end_time.clone(),
                section_id: lesson.and_then(|(lesson, _)| lesson.section_id),
                label: lesson.map(|(lesson, _)| lesson.label.to_owned()),
                label_number: lesson.and_then(|(lesson, _)| label_number(lesson.label)),
                source: lesson.map(|(_, source)| source),
                held: local <= now,
                status: class.status,
                takes_place: class.status.takes_place(),
                meets: class.status.meets(),
                mark: class.status.mark(),
                edited: false,
                keys: class.keys.clone(),
                closed: class.closed.clone(),
            }
        });
        numbered.collect()
    }

    fn anchors(&self, held: &[&ClassTime], marks: &[LessonAnchor]) -> Vec<Anchor> {
        let mut anchors = Vec::new();
        let counted = self.counts_from_start && !self.lessons.is_empty();
        if let Some(first) = held.first().filter(|_| counted) {
            anchors.push(Anchor {
                local: first.local(),
                rail: 0,
                rank: 0,
                source: LessonSource::Counted,
            });
        }
        for planned in &self.plan {
            // The first class on that day of the year, in whichever year the
            // course's quarters fall.
            let mut classes = held.iter();
            let class = classes.find(|class| {
                day(&class.date)
                    .is_some_and(|date| (date.month(), date.day()) == (planned.month, planned.day))
            });
            anchors.extend(class.map(|class| Anchor {
                local: class.local(),
                rail: planned.rail,
                rank: 1,
                source: LessonSource::Plan,
            }));
        }
        for (index, mark) in marks.iter().enumerate() {
            let mut lessons = self.lessons.iter();
            let rail = lessons.position(|lesson| lesson.section_id == Some(mark.section_id));
            if let (Some(rail), Some(local)) = (rail, jst_local(&mark.occurrence)) {
                anchors.push(Anchor {
                    local,
                    rail,
                    rank: 2 + index,
                    source: LessonSource::Marked,
                });
            }
        }
        anchors
    }

    /// The lesson `class` is, counted from the last anchor up to it, and why.
    fn lesson_of(
        &self,
        class: &ClassTime,
        held: &[&ClassTime],
        anchors: &[Anchor],
    ) -> Option<(&RailLesson<'_>, LessonSource)> {
        if !class.status.takes_place() {
            return None;
        }
        let local = class.local();
        let before = anchors.iter().filter(|anchor| anchor.local <= local);
        let anchor = before.max_by(|a, b| a.local.cmp(&b.local).then(a.rank.cmp(&b.rank)))?;
        // Classes after the anchor's time up to this one; a class at
        // the anchor's time is the anchor's lesson.
        let times = held.iter().map(|other| other.local());
        let after = times.filter(|other| anchor.local < *other && *other <= local);
        let lesson = self.lessons.get(anchor.rail + after.count())?;
        let source = if anchor.local == local {
            anchor.source
        } else {
            LessonSource::Counted
        };
        Some((lesson, source))
    }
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
