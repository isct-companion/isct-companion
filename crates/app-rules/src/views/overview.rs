//! A term's overview, and the academic years there is data for.
use crate::error::RuleError;
use crate::schedule::calendar::QuarterRange;
use crate::schedule::course_scope::CoursePlacementActions;
use crate::schedule::credits::declared_term_credits;
use crate::schedule::occurrence::scheduled_courses;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::{calendar, course_scope, credits, exams};
use crate::school::departments::department_key;
use crate::workspace::contracts::{AcademicCalendarDay, Workspace};
use crate::workspace::dates::Term;
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceOverview {
    pub term: String,
    pub current_term: String,
    pub selected_term: String,
    pub today_term: String,
    pub courses_term: String,
    pub range: Option<QuarterRange>,
    pub courses: Vec<crate::workspace::contracts::Course>,
    /// The quarter's lecture roster, including courses with no meeting time.
    pub term_course_ids: Vec<String>,
    pub declared_credits: Option<f64>,
    pub term_credits: f64,
    pub colors: BTreeMap<String, String>,
    pub enrolled_course_ids: Vec<String>,
    pub placements: BTreeMap<String, CoursePlacementActions>,
    pub all_terms: Vec<String>,
    pub default_finder_keys: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AcademicYearIndex {
    pub current_year: i32,
    pub years: Vec<i32>,
}

/// The years with calendar data, with the one `date` falls in and `selected`.
pub(crate) fn academic_years(
    workspace: &Workspace,
    date: &str,
    selected: i32,
) -> Result<AcademicYearIndex, RuleError> {
    let current_year = calendar::academic_year_of(date)?;
    let mut years = vec![current_year, selected];
    let published = workspace.academic_calendar.iter();
    years.extend(published.filter_map(AcademicCalendarDay::year));
    let own = workspace.exceptions.iter();
    years.extend(own.filter_map(|day| calendar::academic_year_of(&day.date).ok()));
    // A year with the person's own quarter starts stays reachable
    // even when no official calendar covers it.
    let configured = workspace.academic_profile.years.iter();
    years.extend(configured.map(|year| year.academic_year));
    years.sort_unstable();
    years.dedup();
    Ok(AcademicYearIndex { current_year, years })
}

pub(crate) struct WorkspaceTerms {
    pub(crate) current: Term,
    pub(crate) selected: String,
    pub(crate) planning: String,
    pub(crate) shown: Term,
    pub(crate) available: Vec<String>,
}

pub(crate) fn workspace_terms(
    workspace: &Workspace,
    school: &SchoolReads,
    requested: &str,
    graded_terms: impl IntoIterator<Item = String>,
) -> Result<WorkspaceTerms, RuleError> {
    let current = workspace.current_term.as_str();
    let current_term = Term::parse(current)?;
    let selected = Some(workspace.selected_term.as_str())
        .filter(|term| Term::parse(term).is_ok())
        .unwrap_or(current);
    let mut available = exams::exam_terms(workspace, school);
    available.extend(graded_terms);
    available.extend(workspace.terms.iter().flatten().cloned());
    available.retain(|term| Term::parse(term).is_ok());
    available.insert(current.to_owned());
    let planning = if available.contains(selected) {
        selected
    } else {
        current
    };
    let shown = if requested.is_empty() {
        planning
    } else {
        requested
    };
    Ok(WorkspaceTerms {
        current: current_term,
        selected: selected.into(),
        planning: planning.into(),
        shown: Term::parse(shown)?,
        available: available.into_iter().collect(),
    })
}

pub(crate) fn workspace_overview(
    workspace: &Workspace,
    school: &SchoolReads,
    term: &str,
) -> Result<WorkspaceOverview, RuleError> {
    let earned = credits::earned_credits_by_term(&workspace.grades);
    let terms = workspace_terms(workspace, school, term, earned.keys().cloned())?;
    let term = terms.shown.to_string();
    let colors = rows::visible(&workspace.courses)
        .map(|course| (course.meta.id.clone(), course.color.clone()))
        .collect();
    let courses = scheduled_courses(workspace, &term);
    let term_course_ids = course_scope::lecture_courses(workspace, Some(&term))
        .into_iter()
        .map(|course| course.meta.id.clone())
        .collect();
    let enrolled_course_ids: Vec<String> = course_scope::enrolments(workspace)
        .filter(|row| row.term_id == term)
        .map(|row| row.course_id.clone())
        .collect();
    let declared_credits = declared_term_credits(&workspace.registrations, &term)?;
    // The current semester's results are not in yet: its declaration counts.
    let earned = earned.get(&term).copied();
    let counted = if same_semester(terms.current, terms.shown) {
        declared_credits.or(earned)
    } else {
        earned.or(declared_credits)
    };
    let term_credits = counted.unwrap_or_else(|| {
        let credits = courses.iter().map(|course| course.credits);
        // Not `sum`: of no course it is -0.
        credits.fold(0.0, |total, credits| total + credits)
    });
    let current_term = terms.current.to_string();
    let department = workspace.settings.department_id.as_deref();
    let default_finder_keys = department.and_then(department_key).into_iter().collect();
    Ok(WorkspaceOverview {
        term: term.clone(),
        today_term: current_term.clone(),
        current_term,
        selected_term: terms.selected,
        courses_term: terms.planning,
        range: calendar::quarter_range(workspace, &term)?,
        courses,
        term_course_ids,
        declared_credits,
        term_credits,
        colors,
        enrolled_course_ids,
        placements: course_scope::placement_actions(workspace, &term),
        all_terms: terms.available,
        default_finder_keys,
    })
}

fn same_semester(a: Term, b: Term) -> bool {
    a.year == b.year && (a.quarter - 1) / 2 == (b.quarter - 1) / 2
}
