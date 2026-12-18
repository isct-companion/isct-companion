//! Published exams and personal corrections, shared by lists, agendas and reminders.
//!
//! A personal correction stores only the fields that differ from the published
//! record, so a later source correction still reaches every field the user did
//! not change. The course link is stored beside those fields but edited apart.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::occurrence::{key_date, names_session, CourseSessions};
use super::SchoolReads;
use super::{
    array, clock_for_periods, display_color, teaching_periods, term_courses, text, visible,
    OccurrenceKind, ScheduleError, TeachingPeriod, Term,
};
use crate::locale::pick;
use crate::rooms::Rooms;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamView {
    pub id: String,
    pub key: String,
    /// `exam`, `quiz` (小テスト, only by the user's mark), or `class` for a
    /// class the exam timetable lists in the exam period. A class enters
    /// agendas as a class, not as an exam.
    #[cfg_attr(feature = "ts", ts(type = "\"exam\" | \"quiz\" | \"class\""))]
    pub kind: String,
    /// `published` for a row of the exam timetable, `session` for a class
    /// session the user marked as an exam or quiz; its key is the session's.
    #[cfg_attr(feature = "ts", ts(type = "\"published\" | \"session\""))]
    pub origin: String,
    pub term: String,
    pub course_id: Option<String>,
    /// The course came from code matching, not from a personal link.
    pub auto_linked: bool,
    pub code: String,
    pub title: String,
    pub date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub periods: Option<[u8; 2]>,
    /// The exam timetable's text or the person's, which the form edits.
    pub room: String,
    /// As shown (`Occurrence::room_label`).
    pub room_label: String,
    /// The building, the room's name and the school's own text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub room_place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<String>,
    pub color: String,
    pub status: String,
    /// Published facts before personal corrections.
    pub source: ExamSchedule,
    /// Date, time, room or title differs from the published record.
    pub edited: bool,
    /// The user's mark, which outranks the published kind and status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "ts",
        ts(optional, type = "\"exam\" | \"quiz\" | \"cancelled\" | \"class\"")
    )]
    pub mark: Option<String>,
    /// The published record moved away from what the user corrected, or left
    /// the timetable. The view keeps the user's values until they choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub conflict: Option<ExamConflict>,
}

impl ExamView {
    /// Over at `now`: past its end time, or, with no time, past its day. A
    /// date or time Core cannot read never counts as over.
    pub(crate) fn ended(&self, now: DateTime<FixedOffset>) -> bool {
        self.end_at().is_ok_and(|end| end <= now)
    }

    /// Its end time, or with no time the start of the next day.
    pub(super) fn end_at(&self) -> Result<DateTime<FixedOffset>, ScheduleError> {
        match self.end_time.as_deref() {
            Some(end) => super::today::at(&self.date, end),
            None => super::today::start_of_next_day(&self.date),
        }
    }

    /// The course whose weekly sessions this timetable row replaces on its
    /// date: a scheduled row an agenda can draw.
    pub(super) fn replaced_course(&self) -> Option<&str> {
        (self.origin == "published"
            && self.status == "scheduled"
            && self.start_time.is_some()
            && self.end_time.is_some())
        .then_some(self.course_id.as_deref())
        .flatten()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamSchedule {
    pub date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub room: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamConflict {
    /// The published facts when the user last corrected the exam. `source`
    /// on the view holds the published facts now.
    pub base: ExamSchedule,
    /// The exam timetable no longer lists this exam.
    pub removed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamAssociation {
    pub courses: Vec<ExamLinkCourse>,
    /// Other exams (not exam-week classes) already linked to the course.
    pub conflicts: Vec<ExamView>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ExamLinkCourse {
    pub id: String,
    pub title: String,
    pub code: String,
}

/// Values from the exam form. An empty or source-equal field follows the
/// published record.
#[derive(Clone, Debug, Default)]
pub(crate) struct ExamCorrection {
    pub date: Option<String>,
    pub(crate) start_time: Option<String>,
    pub(crate) end_time: Option<String>,
    pub room: Option<String>,
}

const EXAM_SCHEDULE_FIELDS: [&str; 5] = ["date", "startTime", "endTime", "periods", "room"];

pub(crate) fn exam_association(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<ExamAssociation, ScheduleError> {
    let (source, courses) = published_source(workspace, school, key)?;
    let conflicts = match course_id {
        Some(course_id) => {
            require_link_course(&courses, course_id)?;
            // The course is one of the exam's year; other years are not walked.
            let year = Term::parse(&source.term)?.year;
            let mut terms = exam_terms(workspace, school);
            terms.retain(|term| Term::parse(term).is_ok_and(|term| term.year == year));
            terms
                .iter()
                .flat_map(|term| exam_views(workspace, school, term))
                .filter(|other| {
                    other.key != key
                        && other.kind == "exam"
                        && other.course_id.as_deref() == Some(course_id)
                })
                .collect()
        }
        None => Vec::new(),
    };
    let courses = courses
        .into_iter()
        .filter_map(|course| {
            Some(ExamLinkCourse {
                id: text(course, "id")?.into(),
                title: text(course, "title").unwrap_or_default().into(),
                code: text(course, "code").unwrap_or_default().into(),
            })
        })
        .collect();
    Ok(ExamAssociation { courses, conflicts })
}

/// The stored correction after replacing the exam's date, time and room
/// corrections, or `None` when nothing personal remains. Saving records the
/// published facts it corrects, so a later change to them reads as a conflict.
pub(crate) fn corrected_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: ExamCorrection,
) -> Result<Option<Value>, ScheduleError> {
    let Ok((view, _)) = published_source(workspace, school, key) else {
        return corrected_session_override(workspace, school, key, correction);
    };
    let source = &view.source;
    let mut row = override_base(workspace, school, &view);
    for field in EXAM_SCHEDULE_FIELDS {
        row.remove(field);
    }
    row.insert("base".into(), base_record(&view, source));
    row.extend(correction_fields(source, correction)?);
    finish_override(row)
}

/// Both the published exam and a marked class use the same correction form.
fn correction_fields(
    source: &ExamSchedule,
    correction: ExamCorrection,
) -> Result<Map<String, Value>, ScheduleError> {
    let mut row = Map::new();
    if let Some(date) = filled(correction.date).filter(|date| *date != source.date) {
        super::parse_civil_date(&date)?;
        row.insert("date".into(), date.into());
    }
    match (filled(correction.start_time), filled(correction.end_time)) {
        (None, None) => {}
        (Some(start), Some(end)) => {
            if (Some(&start), Some(&end)) != (source.start_time.as_ref(), source.end_time.as_ref())
            {
                row.insert("startTime".into(), start.into());
                row.insert("endTime".into(), end.into());
            }
        }
        _ => {
            return Err(ScheduleError::InvalidInput(
                "Enter both a start and an end time.".into(),
            ))
        }
    }
    if let Some(room) = filled(correction.room).filter(|room| *room != source.room) {
        row.insert("room".into(), room.into());
    }
    Ok(row)
}

/// The same form for a class session the user marked as an exam or quiz: the
/// fields move that session, and the mark stays.
fn corrected_session_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: ExamCorrection,
) -> Result<Option<Value>, ScheduleError> {
    let view = existing_override(workspace, key)
        .and_then(|change| {
            let term = session_term(workspace, change)?;
            let sessions = CourseSessions::new(workspace, &school.rooms, &term, None).ok()?;
            session_exam_view(&sessions, &term, key, change)
        })
        .ok_or(ScheduleError::ExamUnavailable)?;
    let source = &view.source;
    let mut row = session_override_base(workspace, key);
    row.insert("mark".into(), view.kind.into());
    // The exam's own fields, never the class's: unmarking or deleting the
    // exam must leave the class where it was.
    let exam = correction_fields(source, correction)?;
    row.insert("exam".into(), Value::Object(exam));
    Ok(Some(Value::Object(row)))
}

/// Whether the form's values differ from the date, times and room the exam
/// shows. Saving unchanged values is not nothing: it settles a conflict with
/// the published timetable as the person's own, so a form saved for another
/// reason (its course link) leaves them alone (`EditExam.if_changed`).
pub(crate) fn correction_changes_exam(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    correction: &ExamCorrection,
) -> bool {
    // The exam as shown, from its own quarter only.
    let Some(shown) = published_source(workspace, school, key)
        .ok()
        .and_then(|(source, _)| {
            exam_views(workspace, school, &source.term)
                .into_iter()
                .find(|view| view.key == key)
        })
    else {
        return true;
    };
    let differs = |form: &Option<String>, shown: Option<&str>| {
        filled(form.clone()) != filled(shown.map(str::to_owned))
    };
    differs(&correction.date, Some(&shown.date))
        || differs(&correction.start_time, shown.start_time.as_deref())
        || differs(&correction.end_time, shown.end_time.as_deref())
        || differs(&correction.room, Some(&shown.room))
}

fn filled(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// The stored override after the user marks one calendar session. A mark
/// that agrees with its published source is dropped so later changes to the
/// exam timetable or teaching calendar still reach it.
pub(crate) fn marked_session_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    mark: &str,
) -> Result<Option<Value>, ScheduleError> {
    if !matches!(mark, "exam" | "quiz" | "cancelled" | "class") {
        return Err(ScheduleError::InvalidInput(
            "Mark a session as an exam, a quiz, cancelled or a normal class.".into(),
        ));
    }
    if let Ok((source, _)) = published_source(workspace, school, key) {
        let mut row = override_base(workspace, school, &source);
        row.remove("mark");
        if mark == "cancelled" || mark != source.kind || source.status == "cancelled" {
            row.insert("mark".into(), mark.into());
        }
        return finish_override(row);
    }
    if key.trim().is_empty() {
        return Err(ScheduleError::InvalidInput(
            "Choose a session to mark.".into(),
        ));
    }
    let mut row = session_override_base(workspace, key);
    if mark == "class" && !source_cancels_session(workspace, school, key)? {
        return Ok(unmarked(row));
    }
    row.insert("mark".into(), mark.into());
    if matches!(mark, "exam" | "quiz") {
        // Always present on an exam mark, even empty, so a marked session is
        // never read as one from before exams kept their own fields.
        let exam = existing_override(workspace, key)
            .and_then(|row| row.get("exam"))
            .filter(|exam| exam.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        row.insert("exam".into(), exam);
    }
    Ok(Some(Value::Object(row)))
}

/// The stored correction after the user deletes this exam from their
/// schedule. A marked class session loses its mark and stays a class; a row
/// of the exam timetable is unlinked from the course, which every schedule
/// surface reads as "not mine" while search still finds it. Marking the
/// session or linking the course again restores it.
pub(crate) fn removed_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<Option<Value>, ScheduleError> {
    if let Ok((source, _)) = published_source(workspace, school, key) {
        return linked_source_override(workspace, school, &source, None);
    }
    if existing_override(workspace, key)
        .and_then(|row| text(row, "mark"))
        .is_none()
    {
        return Err(ScheduleError::ExamUnavailable);
    }
    Ok(unmarked(session_override_base(workspace, key)))
}

/// A class session's override without a mark, kept only while it still
/// moves or hides the session.
fn unmarked(row: Map<String, Value>) -> Option<Value> {
    let moved = ["date", "periods", "startTime", "endTime", "room", "title"]
        .iter()
        .any(|field| row.contains_key(*field));
    (moved || row.get("hidden").and_then(Value::as_bool) == Some(true))
        .then_some(Value::Object(row))
}

/// A class session's override without its mark: identity and the
/// corrections the user made to it.
fn session_override_base(workspace: &Value, key: &str) -> Map<String, Value> {
    let mut row = Map::new();
    if let Some(existing) = existing_override(workspace, key).and_then(Value::as_object) {
        // Before exams kept their own fields, the exam form wrote its date,
        // time and room onto the session itself. On a marked session with no
        // `exam` yet those fields are the exam's: they are left behind here,
        // and the exam form writes them anew.
        let legacy_exam = matches!(
            existing.get("mark").and_then(Value::as_str),
            Some("exam" | "quiz")
        ) && !existing.contains_key("exam");
        for field in [
            "courseId",
            "date",
            "periods",
            "startTime",
            "endTime",
            "room",
            "title",
            "hidden",
        ] {
            if legacy_exam && EXAM_SCHEDULE_FIELDS.contains(&field) {
                continue;
            }
            if let Some(value) = existing.get(field).filter(|value| !value.is_null()) {
                row.insert(field.into(), value.clone());
            }
        }
    }
    row.insert("targetKey".into(), key.into());
    row.insert("targetKind".into(), "course".into());
    row.entry("hidden").or_insert(json!(false));
    row
}

/// Whether the published sources alone (calendar closures, 休講, the 演習
/// rotation) cancel this session, judged without the user's own record.
fn source_cancels_session(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Result<bool, ScheduleError> {
    Ok(super::session_with(workspace, &school.rooms, key, None)?
        .is_some_and(|session| session.cancelled == Some(true)))
}

/// The stored correction after linking the exam to `course_id`, or to no
/// course. Choosing the course code matching would pick returns to automatic
/// matching.
pub(crate) fn linked_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
    course_id: Option<&str>,
) -> Result<Option<Value>, ScheduleError> {
    let (source, courses) = published_source(workspace, school, key)?;
    if let Some(course_id) = course_id {
        require_link_course(&courses, course_id)?;
    }
    linked_source_override(workspace, school, &source, course_id)
}

fn linked_source_override(
    workspace: &Value,
    school: &SchoolReads,
    source: &ExamView,
    course_id: Option<&str>,
) -> Result<Option<Value>, ScheduleError> {
    let mut row = override_base(workspace, school, source);
    row.remove("courseId");
    if course_id != source.course_id.as_deref() {
        row.insert("courseId".into(), course_id.unwrap_or_default().into());
    }
    finish_override(row)
}

/// Source quarters, including marked classes and corrections whose published
/// exam left the feed. Each consumer applies its own date and kind filters.
pub(super) fn exam_terms(
    workspace: &Value,
    school: &SchoolReads,
) -> std::collections::BTreeSet<String> {
    school
        .exams
        .terms()
        .chain(super::placement_terms(workspace))
        .chain(
            array(workspace, "scheduleOverrides")
                .iter()
                .filter(|row| visible(row) && text(row, "targetKind") == Some("exam"))
                .filter_map(|row| row.pointer("/base/term").and_then(Value::as_str)),
        )
        .map(str::to_owned)
        .collect()
}

/// The academic years a read of `from..=to` draws from: those the dates fall
/// in, and those of the classes and exams the person moved into the window
/// from another year. Older years stay stored and are never walked.
pub(super) fn years_reaching(
    workspace: &Value,
    from: &str,
    to: &str,
) -> Result<std::collections::BTreeSet<i32>, ScheduleError> {
    let mut years: std::collections::BTreeSet<i32> = (super::calendar::academic_year_of(from)?
        ..=super::calendar::academic_year_of(to)?)
        .collect();
    for row in array(workspace, "scheduleOverrides")
        .iter()
        .filter(|row| visible(row))
    {
        let session = names_session(row);
        let date = if session {
            super::occurrence::session_date(row)
        } else {
            text(row, "date")
        };
        if !date.is_some_and(|date| date >= from && date <= to) {
            continue;
        }
        let origin = if session {
            text(row, "targetKey")
                .and_then(key_date)
                .and_then(|date| super::calendar::academic_year_of(date).ok())
        } else {
            row.pointer("/base/term")
                .and_then(Value::as_str)
                .and_then(|term| Term::parse(term).ok())
                .map(|term| term.year)
        };
        years.extend(origin);
    }
    Ok(years)
}

/// `exam_terms` a read of `from..=to` draws from (`years_reaching`).
pub(super) fn exam_terms_reaching(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<std::collections::BTreeSet<String>, ScheduleError> {
    let years = years_reaching(workspace, from, to)?;
    let mut terms = exam_terms(workspace, school);
    terms.retain(|term| Term::parse(term).is_ok_and(|term| years.contains(&term.year)));
    Ok(terms)
}

/// Whether quizzes count as exams for Today and reminders.
pub(super) fn quizzes_count(workspace: &Value) -> bool {
    super::reminders::notification_preferences(
        workspace
            .pointer("/settings/notifications")
            .unwrap_or(&Value::Null),
    )
    .quizzes
}

pub(super) fn upcoming_exams(
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    from: &str,
    to: &str,
) -> Result<Vec<(ExamView, DateTime<FixedOffset>)>, ScheduleError> {
    let quizzes = quizzes_count(workspace);
    let mut exams: Vec<_> = exam_terms_reaching(workspace, school, from, to)?
        .iter()
        .flat_map(|term| exam_views(workspace, school, term))
        .filter(|exam| {
            (exam.kind == "exam" || (quizzes && exam.kind == "quiz"))
                && exam.course_id.is_some()
                && exam.status == "scheduled"
                && exam.date.as_str() >= from
                && exam.date.as_str() <= to
        })
        .collect();
    sort_views(&mut exams);
    let mut upcoming = Vec::new();
    for exam in exams {
        if let Some(end) = exam.end_at().ok().filter(|end| *end > now) {
            upcoming.push((exam, end));
        }
    }
    Ok(upcoming)
}

pub(super) fn today_exams(
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    from: &str,
) -> Result<Vec<(ExamView, DateTime<FixedOffset>)>, ScheduleError> {
    let last = super::add_days(from, 14)?;
    upcoming_exams(workspace, school, now, from, &last)
}

/// Every exam of the quarter: the exam timetable with the user's corrections,
/// and the class sessions the user marked as an exam or a quiz.
pub(crate) fn exam_views(workspace: &Value, school: &SchoolReads, term: &str) -> Vec<ExamView> {
    let mut result = published_exam_views(workspace, school, term);
    let sessions = session_exam_views(workspace, &school.rooms, term, &result);
    result.extend(sessions);
    sort_views(&mut result);
    result
}

/// The exam timetable's rows of `term` with the user's corrections, and the
/// corrections whose exam left the timetable. Agendas draw these; a marked
/// class session is drawn from the class itself.
pub(super) fn published_exam_views(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> Vec<ExamView> {
    let teaching = teaching_periods(workspace).unwrap_or_default();
    let courses = term_courses(workspace, term);
    let codes = course_code_keys(&courses);
    let orphans = Orphans::read(workspace, school);
    let mut result = Vec::new();
    for exam in school.exams.of(term) {
        let mut view = source_view_with(
            workspace,
            &school.rooms,
            exam,
            term,
            &teaching,
            &courses,
            &codes,
        );
        let change = existing_override(workspace, &view.key)
            .or_else(|| orphans.adopted_by(workspace, school, exam, term));
        if let Some(change) = change {
            apply_override(&mut view, change, &school.rooms, &courses, &teaching);
        }
        result.push(view);
    }
    for change in orphans.removed(workspace, school, term) {
        if let Some(mut view) = removed_view(change, &school.rooms, term, &courses) {
            apply_override(&mut view, change, &school.rooms, &courses, &teaching);
            result.push(view);
        }
    }
    sort_views(&mut result);
    result
}

/// A range or notification plan can reuse the term's dated rows.
pub(super) fn published_sessions_by_date(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> HashMap<String, Vec<ExamView>> {
    let mut dates: HashMap<_, Vec<_>> = HashMap::new();
    for view in published_exam_views(workspace, school, term) {
        dates.entry(view.date.clone()).or_default().push(view);
    }
    dates
}

/// Class sessions marked as exams or quizzes use the same source and
/// correction as the agenda, without laying out a day of unrelated sessions.
/// As in the agenda, one gives way to a timetable row of its course that
/// day; the mark stays and returns if the row goes.
fn session_exam_views(
    workspace: &Value,
    rooms: &Rooms,
    term: &str,
    published: &[ExamView],
) -> Vec<ExamView> {
    let Ok(sessions) = CourseSessions::new(workspace, rooms, term, None) else {
        return Vec::new();
    };
    array(workspace, "scheduleOverrides")
        .iter()
        .filter(|row| visible(row) && names_session(row))
        .filter_map(|row| session_exam_view(&sessions, term, text(row, "targetKey")?, row))
        .filter(|view| {
            !published.iter().any(|row| {
                row.date == view.date
                    && row
                        .replaced_course()
                        .is_some_and(|id| view.course_id.as_deref() == Some(id))
            })
        })
        .collect()
}

fn session_exam_view(
    sessions: &CourseSessions<'_>,
    term: &str,
    key: &str,
    change: &Value,
) -> Option<ExamView> {
    let mark = text(change, "mark").filter(|mark| matches!(*mark, "exam" | "quiz"))?;
    let original = sessions.original(key).ok()??;
    let source = ExamSchedule {
        date: original.date.clone(),
        start_time: Some(original.start_time.clone()),
        end_time: Some(original.end_time.clone()),
        room: original.room.clone(),
    };
    let block = sessions.edited(original, change)?;
    if block.kind != OccurrenceKind::Exam {
        return None;
    }
    let edited = block.date != source.date
        || Some(&block.start_time) != source.start_time.as_ref()
        || Some(&block.end_time) != source.end_time.as_ref()
        || block.room != source.room;
    Some(ExamView {
        id: key.into(),
        key: key.into(),
        kind: mark.into(),
        origin: "session".into(),
        term: term.into(),
        course_id: block.course_id,
        auto_linked: false,
        code: super::search::course_code_key(block.subtitle.as_deref().unwrap_or_default()),
        title: block.title,
        date: block.date,
        start_time: Some(block.start_time),
        end_time: Some(block.end_time),
        periods: None,
        room: block.room,
        room_label: block.room_label,
        room_place: block.room_place,
        notes: None,
        color: block.color,
        status: "scheduled".into(),
        source,
        edited,
        mark: Some(mark.into()),
        conflict: None,
    })
}

/// The quarter a marked session belongs to: the one whose dates hold it.
/// A quarter ends before the next one starts, and one without known dates
/// schedules nothing.
fn session_term(workspace: &Value, change: &Value) -> Option<String> {
    let date = text(change, "targetKey").and_then(key_date)?;
    super::placement_terms(workspace)
        .find(|term| {
            super::calendar::quarter_range(workspace, term)
                .ok()
                .flatten()
                .is_some_and(|range| range.contains(date))
        })
        .map(str::to_owned)
}

/// Corrections of published exams whose row is gone. The exam timetable names
/// a row after its date, so an exam that moves comes back under a new key;
/// its correction follows it when exactly one uncorrected row of the same
/// quarter, course code and kind remains, and otherwise reads as removed.
struct Orphans<'a> {
    rows: Vec<(&'a Value, Identity)>,
}

#[derive(PartialEq)]
struct Identity {
    term: String,
    code: String,
    kind: String,
}

impl<'a> Orphans<'a> {
    fn read(workspace: &'a Value, school: &SchoolReads) -> Self {
        let rows = array(workspace, "scheduleOverrides")
            .iter()
            .filter(|row| visible(row) && text(row, "targetKind") == Some("exam"))
            .filter(|row| {
                published_row(school, text(row, "targetKey").unwrap_or_default()).is_none()
            })
            .filter_map(|row| {
                let base = row.get("base")?;
                Some((
                    row,
                    Identity {
                        term: text(base, "term")?.into(),
                        code: text(base, "code")?.into(),
                        kind: text(base, "kind").unwrap_or("exam").into(),
                    },
                ))
            })
            .collect();
        Self { rows }
    }

    fn adopted_by(
        &self,
        workspace: &Value,
        school: &SchoolReads,
        exam: &Value,
        term: &str,
    ) -> Option<&'a Value> {
        if self.rows.is_empty() {
            return None;
        }
        let identity = row_identity(exam, term);
        let candidates: Vec<_> = self.rows.iter().filter(|(_, id)| *id == identity).collect();
        let [(orphan, _)] = candidates.as_slice() else {
            return None;
        };
        (uncorrected_rows(workspace, school, &identity) == 1).then_some(*orphan)
    }

    fn removed(&self, workspace: &Value, school: &SchoolReads, term: &str) -> Vec<&'a Value> {
        self.rows
            .iter()
            .filter(|(_, id)| id.term == term)
            .filter(|(_, id)| {
                self.rows.iter().filter(|(_, other)| other == id).count() != 1
                    || uncorrected_rows(workspace, school, id) != 1
            })
            .map(|(row, _)| *row)
            .collect()
    }
}

fn row_identity(exam: &Value, term: &str) -> Identity {
    Identity {
        term: term.into(),
        code: super::search::course_code_key(text(exam, "courseCode").unwrap_or_default()),
        kind: if text(exam, "kind") == Some("class") {
            "class"
        } else {
            "exam"
        }
        .into(),
    }
}

fn uncorrected_rows(workspace: &Value, school: &SchoolReads, identity: &Identity) -> usize {
    school
        .exams
        .of(&identity.term)
        .filter(|exam| {
            row_identity(exam, &identity.term) == *identity
                && existing_override(workspace, exam_key(exam)).is_none()
        })
        .count()
}

/// The correction that applies to this published exam: its own, or the one
/// it adopted from the row it replaced.
fn exam_override<'a>(workspace: &'a Value, school: &SchoolReads, key: &str) -> Option<&'a Value> {
    existing_override(workspace, key).or_else(|| {
        let (exam, term) = published_row(school, key)?;
        Orphans::read(workspace, school).adopted_by(workspace, school, exam, &term)
    })
}

/// The id of a correction this exam adopted from a row that left the
/// timetable, which a save replaces with one under the exam's own key.
pub(crate) fn adopted_exam_override(
    workspace: &Value,
    school: &SchoolReads,
    key: &str,
) -> Option<String> {
    exam_override(workspace, school, key)
        .filter(|row| text(row, "targetKey") != Some(key))
        .and_then(|row| text(row, "id"))
        .map(str::to_owned)
}

/// A corrected exam that left the timetable, rebuilt from the published facts
/// its correction recorded.
fn removed_view(change: &Value, rooms: &Rooms, term: &str, courses: &[&Value]) -> Option<ExamView> {
    let key = text(change, "targetKey")?;
    let base = change.get("base")?;
    let schedule = ExamSchedule {
        date: text(base, "date")?.into(),
        start_time: text(base, "startTime").and_then(super::timing::canonical_clock),
        end_time: text(base, "endTime").and_then(super::timing::canonical_clock),
        room: text(base, "room").unwrap_or_default().into(),
    };
    let course = text(base, "courseId").and_then(|id| {
        courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(id))
    });
    let room = rooms.printed(&schedule.room);
    Some(ExamView {
        id: key.into(),
        key: key.into(),
        kind: text(base, "kind").unwrap_or("exam").into(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.and_then(|row| text(row, "id")).map(str::to_owned),
        auto_linked: course.is_some(),
        code: text(base, "code").unwrap_or_default().into(),
        title: text(base, "title").unwrap_or_default().into(),
        date: schedule.date.clone(),
        start_time: schedule.start_time.clone(),
        end_time: schedule.end_time.clone(),
        periods: None,
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        notes: None,
        color: course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into()),
        status: "scheduled".into(),
        source: schedule.clone(),
        edited: false,
        mark: None,
        conflict: Some(ExamConflict {
            base: schedule,
            removed: true,
        }),
    })
}

/// A corrected exam as the published facts its correction recorded read, with
/// the correction applied when `corrected`, as the timetable applies it: what
/// a restore preview compares. None when the record names no published day.
pub(crate) fn recorded_exam(
    workspace: &Value,
    rooms: &Rooms,
    change: &Value,
    corrected: bool,
) -> Option<ExamView> {
    let term = change
        .pointer("/base/term")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let courses = term_courses(workspace, term);
    let mut view = removed_view(change, rooms, term, &courses)?;
    if corrected {
        let teaching = teaching_periods(workspace).unwrap_or_default();
        apply_override(&mut view, change, rooms, &courses, &teaching);
    }
    Some(view)
}

/// The exam as published, before the user's corrections: a row of the
/// timetable, or the last published facts of a corrected exam that left it.
fn published_source<'a>(
    workspace: &'a Value,
    school: &SchoolReads,
    key: &str,
) -> Result<(ExamView, Vec<&'a Value>), ScheduleError> {
    if let Some((exam, term)) = published_row(school, key) {
        let courses = term_courses(workspace, &term);
        let view = source_view_with(
            workspace,
            &school.rooms,
            exam,
            &term,
            &teaching_periods(workspace).unwrap_or_default(),
            &courses,
            &course_code_keys(&courses),
        );
        return Ok((view, courses));
    }
    existing_override(workspace, key)
        .filter(|row| text(row, "targetKind") == Some("exam"))
        .and_then(|row| {
            let term = row.pointer("/base/term").and_then(Value::as_str)?;
            let courses = term_courses(workspace, term);
            Some((removed_view(row, &school.rooms, term, &courses)?, courses))
        })
        .ok_or(ScheduleError::ExamUnavailable)
}

/// Each of `courses`' code as exam matching compares it, in their order.
fn course_code_keys(courses: &[&Value]) -> Vec<String> {
    courses
        .iter()
        .map(|course| {
            text(course, "code")
                .map(super::search::course_code_key)
                .unwrap_or_default()
        })
        .collect()
}

fn source_view_with(
    workspace: &Value,
    rooms: &Rooms,
    exam: &Value,
    term: &str,
    teaching: &[TeachingPeriod],
    courses: &[&Value],
    codes: &[String],
) -> ExamView {
    let language = rooms.language();
    let id = text(exam, "id").unwrap_or_default();
    // A feed-resolved offering names the course; otherwise match by code.
    let course = match text(exam, "courseId") {
        Some(id) => courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(id)),
        None => matched_course(workspace, courses, codes, term, exam),
    };
    let periods = period_range(exam, teaching);
    let (start_time, end_time) = match periods.and_then(|range| clock(teaching, range)) {
        Some((start, end)) => (Some(start), Some(end)),
        None => (
            text(exam, "startTime").and_then(super::timing::canonical_clock),
            text(exam, "endTime").and_then(super::timing::canonical_clock),
        ),
    };
    let source = ExamSchedule {
        date: text(exam, "date").unwrap_or_default().into(),
        start_time,
        end_time,
        room: pick(exam.get("room"), language).unwrap_or_default().into(),
    };
    let room = rooms.printed(&source.room);
    ExamView {
        id: id.into(),
        key: exam_key(exam).into(),
        kind: if text(exam, "kind") == Some("class") {
            "class"
        } else {
            "exam"
        }
        .into(),
        origin: "published".into(),
        term: term.into(),
        course_id: course.and_then(|row| text(row, "id")).map(str::to_owned),
        auto_linked: course.is_some(),
        code: super::search::course_code_key(text(exam, "courseCode").unwrap_or_default()),
        title: pick(exam.get("label"), language)
            .or_else(|| course.and_then(|row| text(row, "title")))
            .unwrap_or_default()
            .into(),
        date: source.date.clone(),
        start_time: source.start_time.clone(),
        end_time: source.end_time.clone(),
        periods,
        room: room.raw,
        room_label: room.label,
        room_place: room.place,
        notes: pick(exam.get("notes"), language).map(str::to_owned),
        color: course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into()),
        status: text(exam, "status").unwrap_or("scheduled").into(),
        source,
        edited: false,
        mark: None,
        conflict: None,
    }
}

fn apply_override(
    view: &mut ExamView,
    change: &Value,
    rooms: &Rooms,
    courses: &[&Value],
    teaching: &[TeachingPeriod],
) {
    if let Some(course_id) = text(change, "courseId") {
        let course = courses
            .iter()
            .copied()
            .find(|course| text(course, "id") == Some(course_id));
        view.course_id = course.and_then(|row| text(row, "id")).map(str::to_owned);
        view.auto_linked = false;
        view.color = course
            .map(display_color)
            .unwrap_or_else(|| "#c98245".into());
    }
    let filled = |name| text(change, name).filter(|value| !value.trim().is_empty());
    let clock_value = |name| filled(name).and_then(super::timing::canonical_clock);
    if let Some(date) = filled("date") {
        view.date = date.into();
    }
    let timed = if let (Some(start), Some(end)) = (clock_value("startTime"), clock_value("endTime"))
    {
        view.start_time = Some(start);
        view.end_time = Some(end);
        view.periods = None;
        true
    } else if let Some(range) = period_range(change, teaching) {
        let clock = clock(teaching, range);
        view.periods = Some(range);
        view.start_time = clock.as_ref().map(|pair| pair.0.clone());
        view.end_time = clock.map(|pair| pair.1);
        true
    } else {
        false
    };
    if let Some(room) = filled("room").filter(|room| *room != view.room) {
        view.room = room.into();
        view.room_label = room.into();
        view.room_place = None;
    }
    if let Some(title) = filled("title") {
        view.title = title.into();
    }
    view.mark = text(change, "mark").map(str::to_owned);
    match view.mark.as_deref() {
        Some("cancelled") => view.status = "cancelled".into(),
        Some(kind @ ("exam" | "quiz" | "class")) => {
            view.kind = kind.into();
            view.status = "scheduled".into();
        }
        _ => {}
    }
    view.edited = filled("title").is_some()
        || view.date != view.source.date
        || view.start_time != view.source.start_time
        || view.end_time != view.source.end_time
        || view.room != view.source.room;
    // A corrected field conflicts when the published value moved away from
    // the one the user corrected and does not already agree with the user.
    // Another spelling of a room is the same room (`crate::rooms`).
    if view.conflict.is_none() {
        if let Some(base) = change.get("base").and_then(base_schedule) {
            use crate::merge::{three_way, Changed::Conflict};
            let source = &view.source;
            let clock = |start: &Option<String>, end: &Option<String>| (start.clone(), end.clone());
            let date = filled("date").is_some()
                && three_way(&base.date, &view.date, &source.date) == Conflict;
            let time = timed
                && three_way(
                    &clock(&base.start_time, &base.end_time),
                    &clock(&view.start_time, &view.end_time),
                    &clock(&source.start_time, &source.end_time),
                ) == Conflict;
            let room = filled("room").is_some() && {
                let [base, mine, theirs] =
                    [&base.room, &view.room, &source.room].map(|raw| rooms.table().identity(raw));
                three_way(&base, &mine, &theirs) == Conflict
            };
            if date || time || room {
                view.conflict = Some(ExamConflict {
                    base,
                    removed: false,
                });
            }
        }
    }
}

fn base_schedule(base: &Value) -> Option<ExamSchedule> {
    Some(ExamSchedule {
        date: text(base, "date")?.into(),
        start_time: text(base, "startTime").map(str::to_owned),
        end_time: text(base, "endTime").map(str::to_owned),
        room: text(base, "room").unwrap_or_default().into(),
    })
}

/// What a correction records about the exam it corrects: the published
/// schedule it was made against, and who the exam is, to follow it when the
/// timetable renames its row and to show it if the row is removed.
fn base_record(view: &ExamView, schedule: &ExamSchedule) -> Value {
    json!({
        "date": schedule.date,
        "startTime": schedule.start_time,
        "endTime": schedule.end_time,
        "room": schedule.room,
        "term": view.term,
        "code": view.code,
        "kind": if view.kind == "class" { "class" } else { "exam" },
        "title": view.title,
        "courseId": view.course_id,
    })
}

/// A class suffix is part of the identity. Never guess a neighbouring class or
/// a different academic year's course from the base code.
/// `codes` are `courses`' code keys, in their order. Code is a lookup key
/// inside one term, and only the canonical full code counts: a historical
/// LMS alias cannot silently bind an exam.
fn matched_course<'a>(
    workspace: &Value,
    courses: &[&'a Value],
    codes: &[String],
    term: &str,
    exam: &Value,
) -> Option<&'a Value> {
    let code = super::search::course_code_key(text(exam, "courseCode").unwrap_or_default());
    let offering = text(exam, "syllabusCourseId");
    let candidates: Vec<_> = courses
        .iter()
        .copied()
        .zip(codes)
        .filter(|(course, course_code)| {
            (if let Some(offering) = offering {
                text(course, "offeringId") == Some(offering)
            } else {
                !code.is_empty() && **course_code == code
            }) && array(workspace, "memberships").iter().any(|row| {
                super::enrolled(row)
                    && text(row, "termId") == Some(term)
                    && text(row, "courseId") == text(course, "id")
                    && row.pointer("/evidence/provider").and_then(Value::as_str) != Some("manual")
            })
        })
        .map(|(course, _)| course)
        .collect();
    candidates
        .first()
        .filter(|_| candidates.len() == 1)
        .copied()
}

fn published_row<'a>(school: &'a SchoolReads, key: &str) -> Option<(&'a Value, String)> {
    school
        .exams
        .rows()
        .iter()
        .filter(|exam| exam_key(exam) == key)
        .find_map(|exam| Some((exam, exam_term(exam)?)))
}

fn require_link_course(courses: &[&Value], course_id: &str) -> Result<(), ScheduleError> {
    if courses
        .iter()
        .any(|course| text(course, "id") == Some(course_id))
    {
        Ok(())
    } else {
        Err(ScheduleError::InvalidInput(
            "Choose a course from the exam's quarter.".into(),
        ))
    }
}

fn existing_override<'a>(workspace: &'a Value, key: &str) -> Option<&'a Value> {
    array(workspace, "scheduleOverrides")
        .iter()
        .find(|row| visible(row) && text(row, "targetKey") == Some(key))
}

/// Identity and the existing personal fields. The recorded
/// published schedule stays until the user edits the schedule itself, so a
/// conflict outlives marking or linking the exam.
fn override_base(workspace: &Value, school: &SchoolReads, source: &ExamView) -> Map<String, Value> {
    let existing = exam_override(workspace, school, &source.key);
    let mut row = Map::new();
    row.insert("targetKey".into(), source.key.clone().into());
    row.insert("targetKind".into(), "exam".into());
    for field in ["courseId", "title", "mark"] {
        if let Some(value) = existing
            .and_then(|row| row.get(field))
            .filter(|v| !v.is_null())
        {
            row.insert(field.into(), value.clone());
        }
    }
    for field in EXAM_SCHEDULE_FIELDS {
        if let Some(value) = existing.and_then(|row| row.get(field)) {
            row.insert(field.into(), value.clone());
        }
    }
    let schedule = existing
        .and_then(|row| row.get("base"))
        .and_then(base_schedule)
        .unwrap_or_else(|| source.source.clone());
    row.insert("base".into(), base_record(source, &schedule));
    row.insert("hidden".into(), false.into());
    row
}

fn finish_override(row: Map<String, Value>) -> Result<Option<Value>, ScheduleError> {
    let personal = row.contains_key("courseId")
        || row.contains_key("mark")
        || EXAM_SCHEDULE_FIELDS
            .into_iter()
            .chain(["title"])
            .any(|field| row.contains_key(field));
    if !personal {
        return Ok(None);
    }
    // The record write applies `ScheduleOverride::validate`.
    Ok(Some(Value::Object(row)))
}

fn exam_key(exam: &Value) -> &str {
    text(exam, "sourceKey")
        .or_else(|| text(exam, "id"))
        .unwrap_or_default()
}

pub(super) fn exam_term(exam: &Value) -> Option<String> {
    Some(format!(
        "{}-{}",
        exam["academicYear"].as_i64()?,
        text(exam, "quarter")?
    ))
}

fn period_range(row: &Value, teaching: &[TeachingPeriod]) -> Option<[u8; 2]> {
    let values = row.get("periods")?.as_array()?;
    if values.len() != 2 {
        return None;
    }
    let range = [
        u8::try_from(values[0].as_u64()?).ok()?,
        u8::try_from(values[1].as_u64()?).ok()?,
    ];
    clock_for_periods(teaching, range).ok()?;
    Some(range)
}

fn clock(teaching: &[TeachingPeriod], range: [u8; 2]) -> Option<(String, String)> {
    clock_for_periods(teaching, range)
        .ok()
        .map(|(start, end)| (start.to_owned(), end.to_owned()))
}

fn sort_views(views: &mut [ExamView]) {
    views.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then(a.start_time.cmp(&b.start_time))
            .then(a.key.cmp(&b.key))
    });
}
