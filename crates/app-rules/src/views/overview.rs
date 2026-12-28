//! A term's overview, and the academic years there is data for.
use crate::error::RuleError;
use crate::schedule::calendar::QuarterRange;
use crate::schedule::course_scope::CoursePlacementActions;
use crate::schedule::credits::declared_term_credits;
use crate::schedule::occurrence::scheduled_courses;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::{calendar, course_scope, credits, exams};
use crate::workspace::academic_profile::degree_years;
use crate::workspace::contracts::Course;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text};
use crate::workspace::rows;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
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
    pub colors: std::collections::BTreeMap<String, String>,
    pub enrolled_course_ids: Vec<String>,
    pub placements: std::collections::BTreeMap<String, CoursePlacementActions>,
    pub all_terms: Vec<String>,
    /// The quarter on screen is one the person added, which they may remove
    /// once it is empty; the quarters always listed are not.
    pub own_term: bool,
    pub default_finder_keys: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct AcademicYearIndex {
    pub current_year: i32,
    pub years: Vec<i32>,
}

pub(crate) struct WorkspaceTerms {
    pub(crate) current: Term,
    pub(crate) selected: String,
    pub(crate) planning: String,
    pub(crate) shown: Term,
    pub(crate) available: Vec<String>,
    /// The quarters listed whatever they hold: the current academic year's,
    /// and once the admission year is known the four years from it.
    pub(crate) standing: BTreeSet<String>,
}

pub(crate) fn workspace_terms(
    workspace: &Value,
    school: &SchoolReads,
    requested: &str,
    graded_terms: impl IntoIterator<Item = String>,
) -> Result<WorkspaceTerms, RuleError> {
    let current = text(workspace, "currentTerm")
        .or_else(|| (!requested.is_empty()).then_some(requested))
        .ok_or_else(|| RuleError::InvalidInput("Current term is unavailable.".into()))?;
    let current_term = Term::parse(current)?;
    let selected = text(workspace, "selectedTerm")
        .filter(|term| Term::parse(term).is_ok())
        .unwrap_or(current);
    let mut available = exams::exam_terms(workspace, school);
    available.extend(graded_terms);
    available.extend(
        array(workspace, "terms")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned),
    );
    available.retain(|term| Term::parse(term).is_ok());
    let standing: BTreeSet<_> = degree_years(workspace)
        .into_iter()
        .flatten()
        .chain([current_term.year])
        .flat_map(Term::year_terms)
        .collect();
    available.extend(standing.iter().cloned());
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
        standing,
    })
}

pub(crate) fn workspace_overview(
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> Result<WorkspaceOverview, RuleError> {
    let earned = credits::earned_credits_by_term(array(workspace, "grades"));
    let terms = workspace_terms(workspace, school, term, earned.keys().cloned())?;
    let term = terms.shown.to_string();
    let colors = rows::all::<Course>(workspace)
        .map(|course| (course.meta.id, course.color))
        .collect();
    let courses = scheduled_courses(workspace, &term);
    let term_course_ids = course_scope::lecture_courses(workspace, Some(&term))
        .into_iter()
        .map(|course| course.meta.id)
        .collect();
    let enrolled_course_ids: Vec<String> = course_scope::enrolments(workspace)
        .filter(|row| row.term_id == term)
        .map(|row| row.course_id)
        .collect();
    let declared_credits = declared_term_credits(array(workspace, "registrations"), &term)?;
    let current = terms.current;
    let current_term = current.to_string();
    let selected = terms.shown;
    let current_semester =
        current.year == selected.year && (current.quarter - 1) / 2 == (selected.quarter - 1) / 2;
    let term_credits = if current_semester {
        declared_credits.or_else(|| earned.get(&term).copied())
    } else {
        earned.get(&term).copied().or(declared_credits)
    }
    // What the plan adds up to, as the year's plan counts it.
    .unwrap_or_else(|| {
        credits::planned_credits(workspace, selected.year)
            .quarters
            .get(usize::from(selected.quarter).wrapping_sub(1))
            .map_or(0.0, |planned| planned.chosen)
    });
    // The quarter alone, as the one on screen: a search reaches every
    // department, and the person names one when they want it.
    let default_finder_keys = vec!["curr".into()];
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
        own_term: !terms.standing.contains(&term)
            && array(workspace, "terms").contains(&Value::String(term.clone())),
        all_terms: terms.available,
        default_finder_keys,
    })
}
