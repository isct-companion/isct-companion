//! The course finder: the product grammar shared by all shells, and a page of
//! a search over one year's catalog. Its pills and syllabus fan-out rules are
//! application-specific; regex and Unicode normalization handle the parsing
//! primitives. Keeping prepared catalogs between searches is the caller's.
use crate::error::RuleError;
use crate::finder::conditions::normalized;
use crate::school::departments::SyllabusDepartment;
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::dates::Term;
use crate::workspace::records::{array, text_or_empty as text};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};
#[cfg(feature = "ts")]
use ts_rs::TS;

mod catalog;
pub mod clash;
mod conditions;
mod contracts;
mod first_year;
mod matching;
mod personal;
mod required;
mod source;
mod subject_plan;
mod year_plan;

pub use catalog::{FinderCatalog, FinderDepartment};
pub use clash::FinderClash;
pub(crate) use conditions::{condition, factors_of, live_text, Factor};
pub use contracts::*;
pub(crate) use matching::{run, suggest, IndexedCourse};
pub use personal::{chosen_department, FinderPersonal};
pub use required::{required_courses, RequiredCourses, RequiredCoursesRequest};
pub use source::{catalog_years, serves, CatalogCounts, CatalogYears};
pub use subject_plan::{add_refusal, chosen_beside, move_refusal};
pub use year_plan::{
    takes_over_trial, year_choices, year_plan, YearChoices, YearPlan, YearPlanRequest,
};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderContext {
    /// The quarter on screen, the one the timetable beside the search shows:
    /// what `curr` names.
    pub quarter: u8,
    #[serde(default)]
    pub recommended: BTreeMap<String, Recommendation>,
    #[serde(default)]
    pub departments: Vec<FinderDepartment>,
    /// `FinderPersonal::taken`.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    taken: Arc<HashSet<String>>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Recommendation {
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FinderRequest {
    pub year: u16,
    pub term: String,
    /// Explicitly include courses that cannot be newly added to this term.
    #[serde(default)]
    pub include_ineligible: bool,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub input: String,
    #[serde(default)]
    pub action: Option<FinderAction>,
    /// The first matching row to return.
    #[serde(default)]
    pub offset: u32,
    /// How many matching rows to return from `offset`.
    #[serde(default = "default_page_size")]
    pub limit: u32,
    /// A class of the year's timetable, by offering id, to answer for
    /// whatever the search finds: the one open in the syllabus panel.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub opened: Option<String>,
}

fn default_page_size() -> u32 {
    100
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FinderAction {
    Commit { key: String },
    ToggleTime { key: String, append: bool },
    Paste { text: String },
}

/// One page of a search: the conditions as Core read them, what the typed
/// word offers, how many rows match and the rows of this page, and what the
/// timetable highlights. `catalog_version` and `content_revision` name the
/// data it was read from.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderPage {
    pub context: FinderContext,
    pub factors: Vec<Factor>,
    pub duplicates: usize,
    pub keys: Vec<String>,
    pub live: String,
    pub suggestions: Vec<Suggestion>,
    /// Matching rows in all.
    pub total: usize,
    /// How they stand, in the order they are listed; standings with none
    /// left out.
    pub standings: Vec<StandingCount>,
    pub offset: usize,
    pub rows: Vec<FinderRowView>,
    /// The academic year whose syllabus each quarter's rows come from, 1Q
    /// first (`catalog_years`).
    pub catalog_years: [u16; 4],
    /// Stored rows of that catalog.
    pub stored: usize,
    /// Stored rows this study profile cannot newly plan.
    pub ineligible: usize,
    /// The course levels listed (`FinderLevels`).
    pub levels: FinderLevels,
    pub active_slots: Vec<String>,
    /// Catalog offering IDs on the timetable an add would put them on.
    pub placed_offering_ids: Vec<String>,
    pub commit_key: Option<String>,
    pub paste_handled: bool,
    pub pasted: Vec<FinderRowView>,
    /// The asked class (`FinderRequest::opened`) as it stands now, in the
    /// results or not; none when the year's timetable has no such class.
    pub opened: Option<FinderRowView>,
    pub missing_codes: Vec<String>,
    pub ineligible_codes: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub catalog_version: u64,
    pub content_revision: String,
    /// The changes the page reads besides the catalog (`FINDER_READS`); a
    /// change of the shown year's catalog arrives as its own event.
    pub reads: Vec<WorkspaceChange>,
    /// `DataStore::commit_seq` read before the page's data.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

/// What a finder page reads besides the catalog: placed and registered
/// courses, earned credits, terms, plans, busy events and settings.
pub const FINDER_READS: &[WorkspaceChange] = &[
    WorkspaceChange::Courses,
    WorkspaceChange::Registrations,
    WorkspaceChange::Grades,
    WorkspaceChange::Finder,
    WorkspaceChange::Calendar,
    WorkspaceChange::Plans,
    WorkspaceChange::Events,
    WorkspaceChange::Settings,
];

pub fn validate(request: &FinderRequest) -> Result<(), RuleError> {
    Term::parse(&request.term)?;
    if !(1000..=9999).contains(&request.year)
        || request.keys.len() > 200
        || request.keys.iter().any(|k| k.len() > 2048)
        || request.input.len() > 4096
        || request.limit > 1000
    {
        return Err(RuleError::InvalidInput("Course search exceeds its input limits.".into()));
    }
    if matches!(&request.action,Some(FinderAction::Commit{key}|FinderAction::ToggleTime{key,..}) if key.len()>2048)
    {
        return Err(RuleError::InvalidInput("Course condition is too long.".into()));
    }
    Ok(())
}

pub fn page(
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    request: FinderRequest,
    (catalog_version, content_revision): (u64, &str),
) -> Result<FinderPage, RuleError> {
    let departments = SyllabusDepartment::all()
        .iter()
        .map(|department| FinderDepartment::shown(department, catalog.language))
        .collect();
    let ctx = FinderContext {
        quarter: personal.quarter,
        recommended: personal.recommended.clone(),
        departments,
        taken: personal.taken.clone(),
    };
    let mut keys = request.keys;
    match &request.action {
        Some(FinderAction::Commit { key }) => keys.push(key.clone()),
        Some(FinderAction::ToggleTime { key, append }) => {
            if keys.contains(key) {
                keys.retain(|k| k != key);
            } else {
                if !append {
                    keys.retain(|k| condition(k, &ctx).r#type != "time" && k != "集中");
                }
                keys.push(key.clone());
            }
        }
        _ => {}
    }
    let parsed = factors_of(&keys, &ctx);
    if parsed
        .factors
        .iter()
        .filter(|f| f.r#type == "exclude")
        .flat_map(|f| &f.alts)
        .any(|c| c.r#type.starts_with("official-"))
    {
        return Err(RuleError::InvalidInput(
            "Official form filters support inclusion only.".into(),
        ));
    }
    let keys: Vec<_> = parsed
        .factors
        .iter()
        .flat_map(|f| f.alts.iter().map(|c| c.key.clone()))
        .collect();
    let visible = catalog
        .courses
        .iter()
        .zip(&personal.eligible)
        .filter(|(_, eligible)| request.include_ineligible || **eligible)
        .map(|(course, _)| course)
        .filter(|course| {
            personal
                .levels
                .keeps(matching::course_level(&course.course))
        })
        .collect::<Vec<_>>();
    let row = |c: &IndexedCourse| personal.row(c, Vec::new());
    let suggestions = suggest(&request.input, &keys, &visible, &ctx, &row);
    let live = live_text(&request.input, &ctx);
    // Grouped by how each stands, each group in its recommended order.
    let mut matches: Vec<_> = run(&visible, &parsed.factors, &ctx, &live)
        .into_iter()
        .map(|m| (personal.standing(m.course), m))
        .collect();
    matches.sort_by_key(|(standing, _)| *standing);
    let standings = matches
        .chunk_by(|(a, _), (b, _)| a == b)
        .map(|group| StandingCount {
            standing: group[0].0,
            count: group.len(),
        })
        .collect();
    let total = matches.len();
    let offset = (request.offset as usize).min(total);
    let rows = matches
        .into_iter()
        .skip(offset)
        .take(request.limit as usize)
        .map(|(_, m)| personal.row(m.course, m.matched))
        .collect();
    let commit_key =
        if request.input.ends_with(char::is_whitespace) && !request.input.trim().is_empty() {
            let canonical = condition(request.input.trim(), &ctx);
            suggestions.first().and_then(|suggestion| match suggestion {
                Suggestion::Condition { key, condition, .. }
                    if condition.r#type != "text" && *key == canonical.key =>
                {
                    Some(key.clone())
                }
                _ => None,
            })
        } else {
            None
        };
    let active_slots = parsed
        .factors
        .iter()
        .filter(|f| f.r#type == "time")
        .flat_map(|f| &f.alts)
        .flat_map(|c| &c.values)
        .filter_map(|v| {
            Some(format!(
                "{}:{}-{}",
                v.get("day")?.as_u64()?,
                v.get("from")?.as_u64()?,
                v.get("to")?.as_u64()?
            ))
        })
        .collect();
    let mut paste_handled = false;
    let mut pasted = Vec::new();
    let mut missing_codes = Vec::new();
    let mut ineligible_codes = Vec::new();
    if let Some(FinderAction::Paste { text: raw }) = &request.action {
        if raw.len() > 64 * 1024 {
            return Err(RuleError::InvalidInput("Pasted course list is too large.".into()));
        }
        let normalized = normalized(raw);
        let regex = Regex::new(r"(?i)[a-z]{3}\.[a-z][0-9]{3}(?:-[0-9]{2})?")
            .map_err(|e| RuleError::InvalidInput(e.to_string()))?;
        let mut seen = HashSet::new();
        let codes = regex
            .find_iter(&normalized)
            .map(|m| m.as_str().to_uppercase())
            .filter(|code| seen.insert(code.clone()))
            .collect::<Vec<_>>();
        paste_handled = codes.len() >= 2;
        let courses = || catalog.courses.iter();
        let quarter = format!("{}Q", personal.quarter);
        for code in codes.into_iter().filter(|_| paste_handled) {
            let found = courses()
                .find(|c| {
                    text(&c.course, "code") == code
                        && array(&c.course, "quarters").contains(&json!(quarter))
                })
                .or_else(|| courses().find(|c| text(&c.course, "code") == code));
            if let Some(c) = found {
                if personal.ineligible(text(&c.course, "id")) {
                    ineligible_codes.push(code);
                } else if !personal.placed_offerings.contains(text(&c.course, "id")) {
                    pasted.push(personal.row(c, Vec::new()));
                }
            } else {
                missing_codes.push(code);
            }
        }
    }
    Ok(FinderPage {
        context: ctx,
        factors: parsed.factors,
        duplicates: parsed.duplicates,
        keys,
        live,
        suggestions,
        total,
        standings,
        offset,
        rows,
        catalog_years: catalog.years,
        stored: catalog.courses.len(),
        ineligible: personal.ineligible,
        levels: personal.levels,
        active_slots,
        placed_offering_ids: personal.placed_offerings.iter().cloned().collect(),
        commit_key,
        paste_handled,
        pasted,
        opened: request
            .opened
            .as_deref()
            .and_then(|id| catalog.courses.iter().find(|c| text(&c.course, "id") == id))
            .map(row),
        missing_codes,
        ineligible_codes,
        catalog_version,
        content_revision: content_revision.into(),
        reads: FINDER_READS.to_vec(),
        seq: 0,
    })
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        TimeValue::decl(cfg),
        FinderCourse::decl(cfg),
        FinderSchedule::decl(cfg),
        FinderRowView::decl(cfg),
        contracts::RowStanding::decl(cfg),
        contracts::FinderLevels::decl(cfg),
        contracts::StandingCount::decl(cfg),
        Suggestion::decl(cfg),
        FinderContext::decl(cfg),
        Recommendation::decl(cfg),
        FinderDepartment::decl(cfg),
        FinderClash::decl(cfg),
        conditions::Condition::decl(cfg),
        Factor::decl(cfg),
        conditions::Factors::decl(cfg),
        FinderRequest::decl(cfg),
        FinderAction::decl(cfg),
        FinderPage::decl(cfg),
        RequiredCoursesRequest::decl(cfg),
        RequiredCourses::decl(cfg),
        required::Unready::decl(cfg),
        required::FirstYearGuide::decl(cfg),
        required::GuideBasis::decl(cfg),
        required::RequiredCourse::decl(cfg),
        required::RequiredGroup::decl(cfg),
        required::LiberalArtsGroup::decl(cfg),
        required::RequiredStatus::decl(cfg),
        YearPlanRequest::decl(cfg),
        YearPlan::decl(cfg),
        YearChoices::decl(cfg),
        year_plan::TrialDraft::decl(cfg),
        crate::schedule::plan_rows::UnreadablePlan::decl(cfg),
        crate::schedule::plan_rows::PlanRowProblem::decl(cfg),
        year_plan::TrialCheck::decl(cfg),
        year_plan::QuarterPlan::decl(cfg),
        crate::schedule::credits::PlannedClass::decl(cfg),
        year_plan::ClashGroup::decl(cfg),
        year_plan::ClashSlot::decl(cfg),
        year_plan::ClashMember::decl(cfg),
        year_plan::PlanMove::decl(cfg),
        year_plan::MoveTarget::decl(cfg),
    ]
}

#[cfg(test)]
#[path = "../tests/finder.rs"]
mod tests;
