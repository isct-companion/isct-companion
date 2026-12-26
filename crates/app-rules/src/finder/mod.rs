//! The course finder: the product grammar shared by all shells, and a page of
//! a search over one year's catalog. Its pills and syllabus fan-out rules are
//! application-specific; regex and Unicode normalization handle the parsing
//! primitives. Keeping prepared catalogs between searches is the caller's.
use crate::error::RuleError;
use crate::finder::conditions::normalized;
use crate::reviews::ReviewFile;
use crate::school::departments::SyllabusDepartment;
use crate::text::search::searchable;
use crate::workspace::changes::WorkspaceChange;
use crate::workspace::dates::Term;
use crate::workspace::records::text_or_empty as text;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
#[cfg(feature = "ts")]
use ts_rs::TS;

mod browse;
mod catalog;
pub mod clash;
mod conditions;
mod contracts;
mod matching;
mod personal;

pub use browse::{page as browse_page, Sources};
pub use catalog::{FinderCatalog, FinderDepartment};
pub use clash::FinderClash;
pub(crate) use conditions::{condition, factors_of, live_text, Factor};
pub use contracts::*;
pub(crate) use matching::{run, suggest, IndexedCourse};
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
    /// The typed words the catalog spells another way (`text::spelling`).
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    respelled: HashMap<String, String>,
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub(crate) reviews: Option<Arc<ReviewFile>>,
}
impl FinderContext {
    /// `text` as the catalog spells it.
    pub(crate) fn spelled(&self, text: &str) -> String {
        let other = self.respelled.get(&searchable(text));
        other.map_or_else(|| text.to_owned(), String::clone)
    }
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
    /// The typed text the rows are narrowed by, as the catalog spells it.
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
    reviews: Option<&Arc<ReviewFile>>,
) -> Result<FinderPage, RuleError> {
    let departments = SyllabusDepartment::all()
        .iter()
        .map(|department| FinderDepartment::shown(department, catalog.language))
        .collect();
    let mut ctx = FinderContext {
        recommended: personal.recommended.clone(),
        departments,
        taken: personal.taken.clone(),
        respelled: HashMap::new(),
        reviews: reviews.cloned(),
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
    ctx.respelled = keys
        .iter()
        .chain([&request.input])
        .filter(|typed| condition(typed, &ctx).r#type == "text" && !typed.starts_with('!'))
        .filter_map(|typed| {
            let typed = searchable(typed.trim());
            Some((typed.clone(), catalog.respelled(&typed, &[])?))
        })
        .collect();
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
    let visible = personal
        .taught
        .iter()
        .zip(&personal.eligible)
        .filter(|(_, eligible)| request.include_ineligible || **eligible)
        .map(|(course, _)| course.as_ref())
        .collect::<Vec<_>>();
    let row = |c: &IndexedCourse| personal.row(c, Vec::new());
    let suggestions = suggest(&request.input, &keys, &visible, &ctx, &row);
    let live = ctx.spelled(&live_text(&request.input, &ctx));
    let matches = run(&visible, &parsed.factors, &ctx, &searchable(&live));
    let total = matches.len();
    let offset = (request.offset as usize).min(total);
    let rows = matches
        .into_iter()
        .skip(offset)
        .take(request.limit as usize)
        .map(|m| FinderRowView {
            reviews: reviews
                .zip(m.course.subject.as_ref())
                .map(|(file, subject)| file.briefs(subject, &m.course.reviewed_as))
                .unwrap_or_default(),
            ..personal.row(m.course, m.matched)
        })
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
    let mut other_quarter_codes = Vec::new();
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
        for code in codes.into_iter().filter(|_| paste_handled) {
            let named = |c: &&Arc<IndexedCourse>| text(&c.course, "code") == code;
            if let Some(c) = personal.taught.iter().find(named) {
                if personal.ineligible(text(&c.course, "id")) {
                    ineligible_codes.push(code);
                } else if !personal.placed_offerings.contains(text(&c.course, "id")) {
                    pasted.push(personal.row(c, Vec::new()));
                }
            } else if catalog.courses.iter().any(|c| named(&c)) {
                other_quarter_codes.push(code);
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
        offset,
        rows,
        stored: personal.taught.len(),
        ineligible: personal.ineligible,
        active_slots,
        placed_offering_ids: personal.placed_offerings.iter().cloned().collect(),
        commit_key,
        paste_handled,
        pasted,
        missing_codes,
        other_quarter_codes,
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
    ]
}

#[cfg(test)]
#[path = "../tests/finder.rs"]
mod tests;
