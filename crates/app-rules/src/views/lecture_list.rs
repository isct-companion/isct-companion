//! The quarter's lecture list, ordered by each course's next teaching session.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::error::RuleError;
use crate::schedule::course_scope::lecture_courses;
use crate::schedule::credits::earned_credits_by_term;
use crate::schedule::exams::{exam_views, ExamView};
use crate::schedule::occurrence::{AgendaOptions, OccurrenceKind};
use crate::schedule::school_reads::SchoolReads;
use crate::views::overview::workspace_terms;
use crate::views::timetable::calendar_with;
use crate::workspace::contracts::Workspace;
use crate::workspace::dates::{add_days, at, tokyo_date};
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LectureMeeting {
    pub date: String,
    pub start_time: String,
    /// As shown (`Occurrence::room_label`).
    pub room: String,
    pub in_class: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LectureCourse {
    pub id: String,
    pub title: String,
    pub code: String,
    pub instructor: String,
    pub color: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LectureList {
    pub courses: Vec<LectureCourse>,
    pub next_by_course: BTreeMap<String, LectureMeeting>,
    pub exams: Vec<ExamView>,
    /// `exams` by key, in the order the exam list shows them.
    pub exam_groups: LectureExamGroups,
    pub all_terms: Vec<String>,
}

/// The exam list's groups. Exams still to come lead, then the exam-week
/// classes still to come, both earliest first; what is over follows, the
/// latest first, so the exam just sat comes before older ones.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LectureExamGroups {
    /// Exams and quizzes that are not over.
    pub upcoming_keys: Vec<String>,
    /// Exam-week classes that are not over.
    pub class_keys: Vec<String>,
    /// Exams, quizzes and exam-week classes that are over.
    pub ended_keys: Vec<String>,
}

impl LectureExamGroups {
    /// `exams` is in date order, as `exam_views` returns it.
    fn of(exams: &[ExamView], now: DateTime<FixedOffset>) -> Self {
        let mut groups = Self::default();
        for exam in exams {
            let key = exam.key.clone();
            if exam.ended(now) {
                groups.ended_keys.push(key);
            } else if exam.kind == "class" {
                groups.class_keys.push(key);
            } else {
                groups.upcoming_keys.push(key);
            }
        }
        groups.ended_keys.reverse();
        groups
    }
}

pub(crate) fn lecture_list(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
    now: DateTime<FixedOffset>,
) -> Result<LectureList, RuleError> {
    let graded_terms = earned_credits_by_term(&workspace.grades).into_keys();
    let terms = workspace_terms(workspace, school, term, graded_terms)?;
    let term = terms.shown.to_string();
    let next = next_meetings(workspace, school, &term, now)?;
    let mut courses: Vec<_> = lecture_courses(workspace, Some(&term))
        .into_iter()
        .map(|course| LectureCourse {
            id: course.meta.id.clone(),
            title: course.title.clone(),
            code: course.code.clone(),
            instructor: course.instructor.clone(),
            color: course.color.clone(),
        })
        .collect();
    courses.sort_by_cached_key(|course| {
        let meeting = next.get(&course.id);
        let upcoming = meeting.filter(|item| !item.in_class);
        (
            meeting.is_none(),
            upcoming.map(|item| (item.date.clone(), item.start_time.clone())),
            course.title.clone(),
        )
    });
    let exams = exam_views(workspace, school, &term);
    Ok(LectureList {
        courses,
        next_by_course: next,
        exam_groups: LectureExamGroups::of(&exams, now),
        exams,
        all_terms: terms.available,
    })
}

/// Each course's class in progress, or its next one within a week.
fn next_meetings(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
    now: DateTime<FixedOffset>,
) -> Result<BTreeMap<String, LectureMeeting>, RuleError> {
    let date = tokyo_date(now);
    let options = AgendaOptions {
        include_personal: false,
        include_cancelled_courses: true,
    };
    let mut next = BTreeMap::<String, LectureMeeting>::new();
    for day in calendar_with(workspace, school, &date, &add_days(&date, 7)?, options)? {
        let classes = day.occurrences.iter().filter(|block| {
            block.is_active_class()
                && block.kind == OccurrenceKind::Course
                && block.term_id.as_deref() == Some(term)
        });
        for block in classes {
            for slot in block.course_slots() {
                if now >= at(block.end_date.as_deref().unwrap_or(&day.date), slot.end_time)? {
                    continue;
                }
                let earlier = next.get(slot.course_id).is_some_and(|prior| {
                    (prior.date.as_str(), prior.start_time.as_str())
                        <= (day.date.as_str(), slot.start_time)
                });
                if earlier {
                    continue;
                }
                let meeting = LectureMeeting {
                    date: day.date.clone(),
                    start_time: slot.start_time.to_owned(),
                    room: slot.room_label.to_owned(),
                    in_class: at(&day.date, slot.start_time)? <= now,
                };
                next.insert(slot.course_id.to_owned(), meeting);
            }
        }
    }
    Ok(next)
}
