//! The lists of exams: a quarter's, by date, and the ones still to come.
use super::adoption::{stored_changes, Orphans};
use super::marked_class::session_exam_views;
use super::published::TermExams;
use super::view::ExamView;
use crate::error::RuleError;
use crate::schedule::calendar::academic_year_of;
use crate::schedule::course_scope::placement_terms;
use crate::schedule::occurrence::{key_date, recorded_lessons};
use crate::schedule::school_reads::SchoolReads;
use crate::workspace::contracts::{Exam, Workspace};
use crate::workspace::dates::{add_days, Term};
use crate::workspace::rows;
use chrono::{DateTime, FixedOffset};
use std::collections::{BTreeSet, HashMap};

/// Every exam of the quarter: the exam timetable with the user's corrections,
/// and the class sessions the user marked as an exam or a quiz.
pub fn exam_views(workspace: &Workspace, school: &SchoolReads, term: &str) -> Vec<ExamView> {
    exam_views_with(workspace, school, term, |_| true)
}

/// `exam_views` with the timetable's rows `wanted_exam_views` gives.
fn exam_views_with(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
    wanted: impl Fn(&Exam) -> bool,
) -> Vec<ExamView> {
    let mut result = wanted_exam_views(workspace, school, term, wanted);
    let sessions = session_exam_views(workspace, school, term);
    result.extend(sessions);
    sort_views(&mut result);
    result
}

/// The exam timetable's rows of `term` with the user's corrections, and the
/// corrections whose exam left the timetable. Agendas draw these; a marked
/// class session is drawn from the class itself.
pub(crate) fn published_exam_views(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
) -> Vec<ExamView> {
    wanted_exam_views(workspace, school, term, |_| true)
}

/// `published_exam_views` without the exams that are not `wanted` as the
/// school publishes them. One the person changed is always there: the change
/// can put it on any day.
fn wanted_exam_views(
    workspace: &Workspace,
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

    let term_exams = TermExams::new(workspace, &school.rooms, term);
    let mut result = Vec::new();
    for exam in exams {
        let mut view = term_exams.published(exam);
        let own = changes.get(exam.key()).copied();
        let adopted = || Some(&orphans.adopted_by(exam, term)?.change);
        if let Some(change) = own.or_else(adopted) {
            term_exams.correct(&mut view, change);
        }
        result.push(view);
    }
    for change in orphans.removed(term) {
        if let Some(mut view) = term_exams.removed(change) {
            term_exams.correct(&mut view, change);
            result.push(view);
        }
    }
    sort_views(&mut result);
    result
}

/// The term's exams by the day they are on, for a range or a notification
/// plan that asks for the `wanted` ones (`wanted_exam_views`).
pub(crate) fn published_sessions_by_date(
    workspace: &Workspace,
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
pub fn exam_terms(workspace: &Workspace, school: &SchoolReads) -> BTreeSet<String> {
    let corrected = rows::visible(&workspace.schedule_overrides)
        .filter(|row| row.change.names_exam())
        .filter_map(|row| Some(row.change.base.as_ref()?.term.clone()));
    let mut terms = placement_terms(workspace);
    terms.extend(school.exams.terms().map(str::to_owned).chain(corrected));
    terms
}

/// The academic years a read of `from..=to` draws from: those the dates fall
/// in, and those of the classes and exams the person moved into the window
/// from another year. Older years stay stored and are never walked.
pub(crate) fn years_reaching(
    workspace: &Workspace,
    from: &str,
    to: &str,
) -> Result<BTreeSet<i32>, RuleError> {
    let reaches = |date: &str| (from..=to).contains(&date);
    let mut years: BTreeSet<_> = (academic_year_of(from)?..=academic_year_of(to)?).collect();
    for row in rows::visible(&workspace.schedule_overrides) {
        let change = &row.change;
        let (date, origin) = if change.names_session() {
            let own_date = key_date(&change.target_key);
            let origin = own_date.and_then(|date| academic_year_of(date).ok());
            (change.session_date(), origin)
        } else {
            let base = change.base.as_ref();
            let term = base.and_then(|base| Term::parse(&base.term).ok());
            (change.date.as_deref(), term.map(|term| term.year))
        };
        if date.is_some_and(reaches) {
            years.extend(origin);
        }
    }
    for lesson in recorded_lessons(workspace) {
        if reaches(&lesson.shown.to_string()) {
            years.extend(academic_year_of(&lesson.from.to_string()).ok());
        }
    }
    Ok(years)
}

/// `exam_terms` a read of `from..=to` draws from (`years_reaching`).
pub(crate) fn exam_terms_reaching(
    workspace: &Workspace,
    school: &SchoolReads,
    from: &str,
    to: &str,
) -> Result<BTreeSet<String>, RuleError> {
    let years = years_reaching(workspace, from, to)?;
    let mut terms = exam_terms(workspace, school);
    terms.retain(|term| Term::parse(term).is_ok_and(|term| years.contains(&term.year)));
    Ok(terms)
}

pub(crate) fn today_exams(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    from: &str,
) -> Result<Vec<(ExamView, DateTime<FixedOffset>)>, RuleError> {
    let last = add_days(from, 14)?;
    upcoming_exams(workspace, school, now, from, &last)
}

pub(crate) fn upcoming_exams(
    workspace: &Workspace,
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
pub(crate) fn quizzes_count(workspace: &Workspace) -> bool {
    workspace.settings.notifications.quizzes
}

fn sort_views(views: &mut [ExamView]) {
    views.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then(a.start_time.cmp(&b.start_time))
            .then(a.key.cmp(&b.key))
    });
}
