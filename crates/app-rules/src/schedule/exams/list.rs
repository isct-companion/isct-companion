//! The lists of exams: a quarter's, by date, and the ones still to come.
use super::adoption::{stored_changes, Orphans};
use super::correction::{apply_override, removed_view};
use super::marked_class::session_exam_views;
use super::published::{source_view_with, TermCourses};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::occurrence::key_date;
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{Exam, ScheduleChange};
use crate::workspace::dates::{add_days, Term};
use crate::workspace::notifications::notification_preferences;
use crate::workspace::periods::teaching_periods;
use crate::workspace::rows;
use chrono::{DateTime, FixedOffset};
use serde_json::Value;
use std::collections::HashMap;

/// Every exam of the quarter: the exam timetable with the user's corrections,
/// and the class sessions the user marked as an exam or a quiz.
pub fn exam_views(workspace: &Value, school: &SchoolReads, term: &str) -> Vec<ExamView> {
    exam_views_with(workspace, school, term, |_| true)
}

/// `exam_views` with the timetable's rows `wanted_exam_views` gives.
fn exam_views_with(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
    wanted: impl Fn(&Exam) -> bool,
) -> Vec<ExamView> {
    let mut result = wanted_exam_views(workspace, school, term, wanted);
    let sessions = session_exam_views(workspace, &school.rooms, term, &result);
    result.extend(sessions);
    sort_views(&mut result);
    result
}

/// The exam timetable's rows of `term` with the user's corrections, and the
/// corrections whose exam left the timetable. Agendas draw these; a marked
/// class session is drawn from the class itself.
pub(crate) fn published_exam_views(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> Vec<ExamView> {
    wanted_exam_views(workspace, school, term, |_| true)
}

/// `published_exam_views` without the exams that are not `wanted` as the
/// school publishes them. One the person changed is always there: the change
/// can put it on any day.
fn wanted_exam_views(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
    wanted: impl Fn(&Exam) -> bool,
) -> Vec<ExamView> {
    let changes = stored_changes(workspace);
    let orphans = Orphans::read(workspace, school);
    // An orphaned correction may belong to any exam of its quarter.
    let orphaned = orphans.any_in(term);
    let exams: Vec<_> = school
        .exams
        .of(term)
        .filter(|exam| orphaned || changes.contains_key(exam.key()) || wanted(exam))
        .collect();
    if exams.is_empty() && !orphaned {
        return Vec::new();
    }
    let teaching = teaching_periods(workspace).unwrap_or_default();
    let courses = TermCourses::new(workspace, term);
    let mut result = Vec::new();
    for exam in exams {
        let mut view = source_view_with(&school.rooms, exam, term, &teaching, &courses);
        let own = changes.get(exam.key());
        let own = own.and_then(|row| rows::read::<ScheduleChange>(row).ok());
        let change = own.as_ref().or_else(|| {
            let adopted = orphans.adopted_by(workspace, school, exam, term);
            adopted.map(|row| &row.change)
        });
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

/// The term's exams by the day they are on, for a range or a notification
/// plan that asks for the `wanted` ones (`wanted_exam_views`).
pub(crate) fn published_sessions_by_date(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
    wanted: impl Fn(&Exam) -> bool,
) -> HashMap<String, Vec<ExamView>> {
    let mut dates: HashMap<_, Vec<_>> = HashMap::new();
    for view in wanted_exam_views(workspace, school, term, wanted) {
        dates.entry(view.date.clone()).or_default().push(view);
    }
    dates
}

/// Source quarters, including marked classes and corrections whose published
/// exam left the feed. Each consumer applies its own date and kind filters.
pub fn exam_terms(workspace: &Value, school: &SchoolReads) -> std::collections::BTreeSet<String> {
    let corrected = rows::all::<ScheduleChange>(workspace)
        .filter(ScheduleChange::names_exam)
        .filter_map(|change| Some(change.base?.term));
    let mut terms = placement_terms(workspace);
    terms.extend(school.exams.terms().map(str::to_owned).chain(corrected));
    terms
}

/// The academic years a read of `from..=to` draws from: those the dates fall
/// in, and those of the classes and exams the person moved into the window
/// from another year. Older years stay stored and are never walked.
pub(crate) fn years_reaching(
    workspace: &Value,
    from: &str,
    to: &str,
) -> Result<std::collections::BTreeSet<i32>, RuleError> {
    let mut years: std::collections::BTreeSet<i32> =
        (crate::schedule::calendar::academic_year_of(from)?
            ..=crate::schedule::calendar::academic_year_of(to)?)
            .collect();
    for change in rows::all::<ScheduleChange>(workspace) {
        let session = change.names_session();
        let date = if session {
            change.session_date()
        } else {
            change.date.as_deref()
        };
        if !date.is_some_and(|date| date >= from && date <= to) {
            continue;
        }
        let origin = if session {
            key_date(&change.target_key)
                .and_then(|date| crate::schedule::calendar::academic_year_of(date).ok())
        } else {
            let base = change.base.as_ref();
            base.and_then(|base| Term::parse(&base.term).ok())
                .map(|term| term.year)
        };
        years.extend(origin);
    }
    for lesson in crate::schedule::occurrence::recorded_lessons(workspace) {
        let shown = lesson.shown.to_string();
        if shown.as_str() >= from && shown.as_str() <= to {
            years
                .extend(crate::schedule::calendar::academic_year_of(&lesson.from.to_string()).ok());
        }
    }
    Ok(years)
}

/// `exam_terms` a read of `from..=to` draws from (`years_reaching`).
pub(crate) fn exam_terms_reaching(
    workspace: &Value,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<std::collections::BTreeSet<String>, RuleError> {
    let years = years_reaching(workspace, from, to)?;
    let mut terms = exam_terms(workspace, school);
    terms.retain(|term| Term::parse(term).is_ok_and(|term| years.contains(&term.year)));
    Ok(terms)
}

pub(crate) fn today_exams(
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    from: &str,
) -> Result<Vec<(ExamView, DateTime<FixedOffset>)>, RuleError> {
    let last = add_days(from, 14)?;
    upcoming_exams(workspace, school, now, from, &last)
}

pub(crate) fn upcoming_exams(
    workspace: &Value,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    from: &str,
    to: &str,
) -> Result<Vec<(ExamView, DateTime<FixedOffset>)>, RuleError> {
    let quizzes = quizzes_count(workspace);
    let mut exams: Vec<_> = exam_terms_reaching(workspace, school, from, to)?
        .iter()
        .flat_map(|term| {
            exam_views_with(workspace, school, term, |exam| {
                (from..=to).contains(&exam.date.as_str())
            })
        })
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

/// Whether quizzes count as exams for Today and reminders.
pub(crate) fn quizzes_count(workspace: &Value) -> bool {
    notification_preferences(
        workspace
            .pointer("/settings/notifications")
            .unwrap_or(&Value::Null),
    )
    .quizzes
}

fn sort_views(views: &mut [ExamView]) {
    views.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then(a.start_time.cmp(&b.start_time))
            .then(a.key.cmp(&b.key))
    });
}
