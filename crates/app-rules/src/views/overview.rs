//! A term's overview, and the academic years there is data for.
use crate::error::RuleError;
use crate::schedule::calendar::QuarterRange;
use crate::schedule::course_scope::CoursePlacementActions;
use crate::schedule::credits::declared_term_credits;
use crate::schedule::occurrence::scheduled_courses;
use crate::schedule::school_reads::SchoolReads;
use crate::schedule::{calendar, course_scope, credits, exams};
use crate::school::departments::department_key;
use crate::workspace::colors::display_color;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    #[cfg_attr(feature = "ts", ts(type = "unknown[]"))]
    pub courses: Vec<Value>,
    /// The quarter's lecture roster, including courses with no meeting time.
    pub term_course_ids: Vec<String>,
    pub declared_credits: Option<f64>,
    pub term_credits: f64,
    pub colors: std::collections::BTreeMap<String, String>,
    pub enrolled_course_ids: Vec<String>,
    pub placements: std::collections::BTreeMap<String, CoursePlacementActions>,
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

pub(crate) struct WorkspaceTerms {
    pub(crate) current: Term,
    pub(crate) selected: String,
    pub(crate) planning: String,
    pub(crate) shown: Term,
    pub(crate) available: Vec<String>,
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
    workspace: &Value,
    school: &SchoolReads,
    term: &str,
) -> Result<WorkspaceOverview, RuleError> {
    let earned = credits::earned_credits_by_term(array(workspace, "grades"));
    let terms = workspace_terms(workspace, school, term, earned.keys().cloned())?;
    let term = terms.shown.to_string();
    let colors = array(workspace, "courses")
        .iter()
        .filter(|course| visible(course))
        .filter_map(|course| Some((text(course, "id")?.to_owned(), display_color(course))))
        .collect();
    let courses = scheduled_courses(workspace, &term);
    let term_course_ids = course_scope::lecture_courses(workspace, Some(&term))
        .into_iter()
        .filter_map(|course| text(course, "id").map(str::to_owned))
        .collect();
    let enrolled_course_ids: Vec<String> = array(workspace, "memberships")
        .iter()
        .filter(|row| visible(row) && text(row, "termId") == Some(term.as_str()))
        .filter_map(|row| text(row, "courseId").map(str::to_owned))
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
    .unwrap_or_else(|| {
        courses
            .iter()
            .filter_map(|course| course.get("credits").and_then(Value::as_f64))
            // Not `sum`: of no course it is -0.
            .fold(0.0, |total, credits| total + credits)
    });
    let mut default_finder_keys = vec![if selected == current {
        "curr".into()
    } else {
        format!("{}Q", selected.quarter)
    }];
    let department_id = workspace
        .pointer("/settings/departmentId")
        .and_then(Value::as_str);
    if let Some(key) = department_id.and_then(department_key) {
        default_finder_keys.push(key);
    }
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
