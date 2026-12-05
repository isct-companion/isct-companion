//! Which lesson (第N回) each class of a course is, over the whole of the
//! course's quarters (slotledger `3eb157`).
//!
//! The classes are those that take place: the weekly meetings on teaching
//! days, with holidays, replacement days, the person's cancellations and
//! moved sessions applied, exams left out. Lessons are counted in order from
//! anchors, each taking over from its own class: the quarter's first class
//! is the first lesson; a date the course's 授業計画 table gives a lesson
//! (第3回 10/16) places that lesson on the class of that day; a lesson the
//! person set for a class places it there. Every class after an anchor is
//! the next lesson, until the next anchor.
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::course_scope::course_terms;
use super::exams::published_exam_views;
use super::occurrence::{AgendaOptions, CourseSessions, OccurrenceKind};
use super::{array, text, visible, ScheduleError, SchoolReads};

/// A lesson the person set for a class, as the course stores it.
/// `SetLessonMarks` puts a list read from `CourseContent.marks` back.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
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

/// One class of the course and the lesson it is.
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
    pub source: Option<LessonSource>,
    /// The class has begun.
    pub held: bool,
}

/// A class as the timetable holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ClassTime {
    pub(crate) date: String,
    pub(crate) start_time: String,
    pub(crate) end_time: String,
}

impl ClassTime {
    /// `YYYY-MM-DDTHH:MM` in JST, which orders classes.
    fn local(&self) -> String {
        format!("{}T{}", self.date, self.start_time)
    }

    fn occurrence(&self) -> String {
        format!("{}:00+09:00", self.local())
    }
}

/// The course's classes over every quarter it belongs to, in order. Blocks
/// of one course that meet back to back on a day are one class.
pub(crate) fn course_classes(
    workspace: &Value,
    school: &SchoolReads,
    course_id: &str,
) -> Result<Vec<ClassTime>, ScheduleError> {
    let Some(course) = array(workspace, "courses")
        .iter()
        .find(|row| visible(row) && text(row, "id") == Some(course_id))
    else {
        return Ok(Vec::new());
    };
    let mut classes: Vec<ClassTime> = Vec::new();
    for term in course_terms(workspace, course) {
        let sessions = CourseSessions::new(workspace, &term, None)?;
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
                ..AgendaOptions::default()
            };
            for block in sessions.agenda_on(&date, &published, options)? {
                // An exam is not a lesson; a quiz is held in class.
                if block.kind == OccurrenceKind::Exam && block.quiz != Some(true) {
                    continue;
                }
                if let Some(slot) = block
                    .course_slots()
                    .find(|slot| slot.course_id == course_id)
                {
                    classes.push(ClassTime {
                        date: block.date.clone(),
                        start_time: slot.start_time.to_owned(),
                        end_time: slot.end_time.to_owned(),
                    });
                }
            }
        }
    }
    classes.sort_by_key(ClassTime::local);
    let mut merged: Vec<ClassTime> = Vec::with_capacity(classes.len());
    for class in classes {
        match merged.last_mut() {
            Some(last) if last.date == class.date && class.start_time <= last.end_time => {
                if class.end_time > last.end_time {
                    last.end_time = class.end_time;
                }
            }
            _ => merged.push(class),
        }
    }
    Ok(merged)
}

/// A lesson of the rail, as alignment reads it.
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
    let mut anchors = Vec::new();
    if let Some(first) = classes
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
        if let Some(class) = classes.iter().find(|class| {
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
            let lesson = anchor.and_then(|anchor| {
                // Classes after the anchor's time up to this one; a class at
                // the anchor's time is the anchor's lesson.
                let after = classes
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
                source: lesson.map(|(_, source)| source),
                held: local <= now_local,
            }
        })
        .collect()
}

/// The marks a course stores (`overrides.lessonLog`), in the order set.
pub(crate) fn stored_marks(course: &Value) -> Vec<LessonAnchor> {
    course
        .pointer("/overrides/lessonLog")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|mark| {
            Some(LessonAnchor {
                occurrence: text(mark, "occurrence")?.to_owned(),
                section_id: mark.get("sectionId").and_then(Value::as_u64)?,
            })
        })
        .collect()
}

/// The class a "this class" mark is recorded against: the one in progress or
/// held earlier today, else the next one, else the last.
pub(crate) fn class_at(classes: &[ClassLesson], today: &str) -> Option<usize> {
    let last_held = classes.iter().rposition(|class| class.held);
    last_held
        .filter(|&index| classes[index].date == today)
        .or_else(|| classes.iter().position(|class| !class.held))
        .or(last_held)
}

/// Whether two RFC 3339 times name the same class.
pub(crate) fn same_class(a: &str, b: &str) -> bool {
    a == b || jst_local(a).is_some_and(|a| Some(a) == jst_local(b))
}
