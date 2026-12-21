//! The lists of exams: a quarter's, by date, and the ones still to come.
use super::adoption::{existing_override, Orphans};
use super::correction::{apply_override, removed_view};
use super::marked_class::session_exam_views;
use super::published::{course_code_keys, source_view_with};
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::course_scope::{placement_terms, term_courses};
use crate::schedule::occurrence::{key_date, names_session};
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::dates::{add_days, Term};
use crate::workspace::notifications::notification_preferences;
use crate::workspace::periods::teaching_periods;
use crate::workspace::records::{array, text, visible};
use chrono::{DateTime, FixedOffset};
use serde_json::Value;
use std::collections::HashMap;

/// Every exam of the quarter: the exam timetable with the user's corrections,
/// and the class sessions the user marked as an exam or a quiz.
pub fn exam_views(workspace: &Value, school: &SchoolReads, term: &str) -> Vec<ExamView> {
    let mut result = published_exam_views(workspace, school, term);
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
pub(crate) fn published_sessions_by_date(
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

/// Source quarters, including marked classes and corrections whose published
/// exam left the feed. Each consumer applies its own date and kind filters.
pub fn exam_terms(workspace: &Value, school: &SchoolReads) -> std::collections::BTreeSet<String> {
    school
        .exams
        .terms()
        .chain(placement_terms(workspace))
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
pub(crate) fn years_reaching(
    workspace: &Value,
    from: &str,
    to: &str,
) -> Result<std::collections::BTreeSet<i32>, RuleError> {
    let mut years: std::collections::BTreeSet<i32> =
        (crate::schedule::calendar::academic_year_of(from)?
            ..=crate::schedule::calendar::academic_year_of(to)?)
            .collect();
    for row in array(workspace, "scheduleOverrides")
        .iter()
        .filter(|row| visible(row))
    {
        let session = names_session(row);
        let date = if session {
            crate::schedule::occurrence::session_date(row)
        } else {
            text(row, "date")
        };
        if !date.is_some_and(|date| date >= from && date <= to) {
            continue;
        }
        let origin = if session {
            text(row, "targetKey")
                .and_then(key_date)
                .and_then(|date| crate::schedule::calendar::academic_year_of(date).ok())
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
