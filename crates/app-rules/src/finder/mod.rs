//! The course finder: the product grammar shared by all shells, and a page of
//! a search over one year's catalog. Its pills and syllabus fan-out rules are
//! application-specific; regex and Unicode normalization handle the parsing
//! primitives. Keeping prepared catalogs between searches is the caller's.
use crate::error::RuleError;
use crate::school::departments::SyllabusDepartment;
use crate::workspace::changes::{loaded_fields, WorkspaceChange};
use crate::workspace::dates::Term;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};
#[cfg(feature = "ts")]
use ts_rs::TS;

mod catalog;
pub mod clash;
mod conditions;
mod contracts;
mod matching;
mod pasted;
mod personal;

pub use catalog::{FinderCatalog, FinderDepartment};
pub use clash::FinderClash;
use conditions::{condition, factors_of, live_text, Factor, Factors, Filter};
pub use contracts::*;
use matching::Search;
use pasted::PastedCodes;
pub use personal::{chosen_department, FinderPersonal};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderContext {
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
    pub offset: usize,
    pub rows: Vec<FinderRowView>,
    /// Stored courses taught in the term.
    pub stored: usize,
    /// Courses of the term this study profile cannot newly plan.
    pub ineligible: usize,
    pub active_slots: Vec<String>,
    /// Catalog offering IDs on the term's timetable.
    pub placed_offering_ids: Vec<String>,
    pub commit_key: Option<String>,
    pub paste_handled: bool,
    pub pasted: Vec<FinderRowView>,
    pub missing_codes: Vec<String>,
    /// Pasted codes the year has, but not in the term.
    pub other_quarter_codes: Vec<String>,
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

/// The workspace fields a finder page reads: those of `FINDER_READS`, and the
/// study guides' list, which only the finder computes from.
pub fn finder_fields() -> BTreeSet<&'static str> {
    let mut fields = loaded_fields(FINDER_READS.iter().copied());
    fields.insert("recommendedCourses");
    fields
}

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
    match &request.action {
        Some(FinderAction::Commit { key } | FinderAction::ToggleTime { key, .. })
            if key.len() > 2048 =>
        {
            Err(RuleError::InvalidInput("Course condition is too long.".into()))
        }
        _ => Ok(()),
    }
}

pub fn page(
    catalog: &FinderCatalog,
    personal: &FinderPersonal,
    request: FinderRequest,
    (catalog_version, content_revision): (u64, &str),
) -> Result<FinderPage, RuleError> {
    let departments = SyllabusDepartment::all().iter();
    let ctx = FinderContext {
        recommended: personal.recommended.clone(),
        departments: departments
            .map(|department| FinderDepartment::shown(department, catalog.language))
            .collect(),
        taken: personal.taken.clone(),
    };
    let chosen = chosen_keys(request.keys, request.action.as_ref(), &ctx);
    let Factors { factors, duplicates } = factors_of(&chosen, &ctx);
    let conditions = factors.iter().flat_map(|factor| &factor.alts);
    let keys: Vec<_> = conditions.map(|condition| condition.key.clone()).collect();

    let search = Search {
        courses: personal.listed(request.include_ineligible),
        keys: &keys,
        factors: &factors,
        ctx: &ctx,
    };
    let suggestions = search.suggest(&request.input, |course| personal.row(course, Vec::new()));
    let live = live_text(&request.input, &ctx);
    let matches = search.matches(&live);
    let total = matches.len();
    let offset = (request.offset as usize).min(total);
    let shown = matches.into_iter().skip(offset);
    let rows = shown
        .take(request.limit as usize)
        .map(|found| personal.row(found.course, found.matched))
        .collect();
    let pasted = match &request.action {
        Some(FinderAction::Paste { text }) => PastedCodes::read(text, catalog, personal)?,
        _ => PastedCodes::default(),
    };

    Ok(FinderPage {
        commit_key: commit_key(&request.input, &suggestions, &ctx),
        active_slots: active_slots(&factors),
        context: ctx,
        factors,
        duplicates,
        keys,
        live,
        suggestions,
        total,
        offset,
        rows,
        stored: personal.taught.len(),
        ineligible: personal.ineligible,
        placed_offering_ids: personal.placed_offerings.iter().cloned().collect(),
        paste_handled: pasted.is_list,
        pasted: pasted.rows,
        missing_codes: pasted.missing,
        other_quarter_codes: pasted.other_quarter,
        ineligible_codes: pasted.ineligible,
        catalog_version,
        content_revision: content_revision.into(),
        reads: FINDER_READS.to_vec(),
        seq: 0,
    })
}

/// The keys the search has once `action` is taken.
fn chosen_keys(
    mut keys: Vec<String>,
    action: Option<&FinderAction>,
    ctx: &FinderContext,
) -> Vec<String> {
    match action {
        Some(FinderAction::Commit { key }) => keys.push(key.clone()),
        Some(FinderAction::ToggleTime { key, .. }) if keys.contains(key) => {
            keys.retain(|chosen| chosen != key);
        }
        Some(FinderAction::ToggleTime { key, append }) => {
            if !append {
                keys.retain(|key| condition(key, ctx).r#type != "time" && key != "集中");
            }
            keys.push(key.clone());
        }
        Some(FinderAction::Paste { .. }) | None => {}
    }
    keys
}

/// The condition a word becomes when a space ends it.
fn commit_key(input: &str, suggestions: &[Suggestion], ctx: &FinderContext) -> Option<String> {
    let typed = input.trim();
    if !input.ends_with(char::is_whitespace) || typed.is_empty() {
        return None;
    }
    let named = condition(typed, ctx).key;
    match suggestions.first()? {
        Suggestion::Condition { key, condition, .. }
            if condition.r#type != "text" && *key == named =>
        {
            Some(named)
        }
        _ => None,
    }
}

/// The timetable's cells the time conditions name (`2:3-4`).
fn active_slots(factors: &[Factor]) -> Vec<String> {
    let times = factors.iter().filter(|factor| factor.r#type == "time");
    let slots = times.flat_map(|factor| &factor.alts);
    slots
        .filter_map(|condition| {
            let Filter::Time(time) = &condition.filter else {
                return None;
            };
            Some(format!("{}:{}-{}", time.day?, time.from?, time.to?))
        })
        .collect()
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        TimeValue::decl(cfg),
        FinderCourse::decl(cfg),
        FinderSchedule::decl(cfg),
        FinderRowView::decl(cfg),
        Suggestion::decl(cfg),
        FinderContext::decl(cfg),
        Recommendation::decl(cfg),
        FinderDepartment::decl(cfg),
        FinderClash::decl(cfg),
        conditions::Condition::decl(cfg),
        Factor::decl(cfg),
        Factors::decl(cfg),
        FinderRequest::decl(cfg),
        FinderAction::decl(cfg),
        FinderPage::decl(cfg),
    ]
}

#[cfg(test)]
#[path = "../tests/finder.rs"]
mod tests;
