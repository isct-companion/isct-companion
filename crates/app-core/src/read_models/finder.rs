//! The finder as Core keeps it ready: the catalog and the personal context
//! prepared between searches. The grammar and a page of results are
//! `app_rules::finder`'s.
use super::{schedule, ReadModelError};
use app_infra::lock::Guarded;
use app_local::store::{DataError, DataStore};
use app_rules::{
    error::{Coded, ErrorCode, RuleError},
    finder::{
        page, required_courses, serves, validate, year_choices, year_plan, CatalogYears,
        FinderCatalog, FinderPage, FinderPersonal, FinderRequest, RequiredCourses,
        RequiredCoursesRequest, YearChoices, YearPlan, YearPlanRequest, FINDER_READS,
    },
    rooms::Rooms,
    text::locale::ContentLanguage,
    views::query::{WorkspaceQuery, WorkspaceQueryResult},
    workspace::{changes::loaded_fields, dates::Term},
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error)]
pub enum FinderError {
    #[error("{0}")]
    InvalidInput(String),
    #[error(transparent)]
    Schedule(#[from] RuleError),
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("Course finder data is invalid: {0}")]
    Compatibility(#[from] serde_json::Error),
}

impl Coded for FinderError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
            Self::Schedule(error) => error.code(),
            Self::Data(error) => error.code(),
            Self::Compatibility(_) => ErrorCode::Compatibility,
        }
    }

    fn params(&self) -> std::collections::HashMap<String, String> {
        match self {
            Self::Data(error) => error.params(),
            Self::Schedule(error) => error.params(),
            _ => Default::default(),
        }
    }
}

/// Core's finder caches. Typing reruns only the filter and suggestions: the
/// prepared catalog is kept per year, catalog version and syllabus language,
/// and the personal context per catalog, workspace content and term.
///
/// The planner moves between the quarters of two years (this one and the
/// next it plans), so both years' catalogs stay prepared, and each quarter's
/// context while the workspace content is unchanged: going back to a
/// quarter already searched needs no build.
///
/// Queries run concurrently with each other and with commits. Each entry is
/// built while its lock is held, so queries that miss together build it
/// once and the later ones reuse it. The two locks are never held together,
/// and a build reads only pooled store connections, which never wait.
#[derive(Default)]
pub(crate) struct FinderCache {
    /// The most recently used last.
    catalog: Mutex<Vec<CatalogEntry>>,
    /// Entries of one workspace content, the most recently used last.
    personal: Mutex<Vec<PersonalEntry>>,
}
type CatalogEntry = ((u16, [u64; 3], ContentLanguage), Arc<FinderCatalog>);
type PersonalEntry = (Arc<FinderCatalog>, (String, String), Arc<FinderPersonal>);
/// Prepared catalogs kept: the year on screen and the one beside it.
const CATALOG_YEARS: usize = 2;
/// Quarter contexts kept: every quarter of both years.
const PERSONAL_TERMS: usize = 2 * 4;

/// The entry `matches` picks, moved to the end as the most recently used.
fn reuse<T: Clone>(entries: &mut Vec<T>, matches: impl Fn(&T) -> bool) -> Option<T> {
    let index = entries.iter().position(matches)?;
    let entry = entries.remove(index);
    entries.push(entry.clone());
    Some(entry)
}
impl FinderCache {
    pub(crate) fn query(
        &self,
        store: &DataStore,
        request: FinderRequest,
    ) -> Result<FinderPage, ReadModelError> {
        let seq = store.commit_seq();
        // Only what a page reads besides the catalog; cached, so each
        // keystroke reads the same view.
        let fields = finder_fields();
        let (workspace, _, content_revision) = store.view(&fields)?;
        let mut page = self.page(store, &workspace, &content_revision, request)?;
        page.seq = seq;
        Ok(page)
    }

    /// A department's required courses against the plan of the year on screen.
    pub(crate) fn required(
        &self,
        store: &DataStore,
        request: RequiredCoursesRequest,
    ) -> Result<RequiredCourses, ReadModelError> {
        self.year(store, &request.term, |workspace, catalog, personal, seq| {
            let mut found = required_courses(workspace, catalog, personal, &request)?;
            found.seq = seq;
            Ok(found)
        })
    }

    /// What the quarters of the year on screen add up to, and how its trial
    /// drafts stand against the catalog; not the person's search context.
    pub(crate) fn year_plan(
        &self,
        store: &DataStore,
        request: YearPlanRequest,
    ) -> Result<YearPlan, ReadModelError> {
        let seq = store.commit_seq();
        let (workspace, _, _) = store.view(&finder_fields())?;
        let (_, catalog) = self.catalog(store, catalog_year(&request.term)?, &workspace)?;
        let mut found = year_plan(&workspace, &catalog, &request)?;
        found.seq = seq;
        Ok(found)
    }

    /// The clashes of the year on screen, with the ways out of each, and
    /// where each draft can move.
    pub(crate) fn year_choices(
        &self,
        store: &DataStore,
        request: YearPlanRequest,
    ) -> Result<YearChoices, ReadModelError> {
        self.year(store, &request.term, |workspace, catalog, personal, seq| {
            let mut found = year_choices(workspace, catalog, personal, &request)?;
            found.seq = seq;
            Ok(found)
        })
    }

    /// Answers `read` from the catalog and the person's context the search
    /// for the quarter `term` uses.
    fn year<T>(
        &self,
        store: &DataStore,
        term: &str,
        read: impl FnOnce(&Value, &FinderCatalog, &FinderPersonal, u64) -> Result<T, RuleError>,
    ) -> Result<T, ReadModelError> {
        let seq = store.commit_seq();
        let fields = finder_fields();
        let (workspace, _, content_revision) = store.view(&fields)?;
        let (_, catalog) = self.catalog(store, catalog_year(term)?, &workspace)?;
        let personal = self.personal(&catalog, &workspace, &content_revision, term)?;
        Ok(read(&workspace, &catalog, &personal, seq)?)
    }

    /// Builds the course finder for the quarter the planner opens on (the
    /// overview's `courses_term`): the year's catalog and the person's
    /// context, which the first search would otherwise wait for. A shell
    /// that shows the finder calls it once its first page has rendered; a
    /// search that comes in while it runs waits for this build, not its own.
    pub(crate) fn prepare(&self, store: &DataStore) -> Result<(), ReadModelError> {
        let overview = schedule::answer(
            store,
            vec![WorkspaceQuery::WorkspaceOverview { term: String::new() }],
        )?;
        let Some(WorkspaceQueryResult::WorkspaceOverview(overview)) =
            overview.values.into_iter().next()
        else {
            return Ok(());
        };
        let term = overview.courses_term;
        let year = catalog_year(&term)?;
        self.query(
            store,
            FinderRequest {
                year,
                term,
                include_ineligible: false,
                keys: overview.default_finder_keys,
                input: String::new(),
                action: None,
                offset: 0,
                limit: 0,
                opened: None,
            },
        )?;
        Ok(())
    }

    fn page(
        &self,
        store: &DataStore,
        workspace: &Value,
        content_revision: &str,
        request: FinderRequest,
    ) -> Result<FinderPage, FinderError> {
        validate(&request)?;
        let (catalog_version, catalog) = self.catalog(store, request.year, workspace)?;
        let personal = self.personal(&catalog, workspace, content_revision, &request.term)?;
        Ok(page(&catalog, &personal, request, (catalog_version, content_revision))?)
    }
    fn catalog(
        &self,
        store: &DataStore,
        year: u16,
        workspace: &Value,
    ) -> Result<(u64, Arc<FinderCatalog>), FinderError> {
        let mut entries = self.catalog.guard();
        // Read under the lock, so a query that waited for a build sees that
        // build's version or a newer one. The version is read before the
        // rows: a commit in between moves it again, so newer rows are never
        // kept under an older version.
        let version = store.catalog_version();
        let key = (
            year,
            [version, store.subject_version(), store.room_table_version()],
            ContentLanguage::of(workspace),
        );
        if let Some((_, catalog)) = reuse(&mut entries, |(k, _)| *k == key) {
            return Ok((version, catalog));
        }
        let years = store.catalog_years(year)?;
        let offerings = offerings(store, &years)?;
        let catalog = Arc::new(FinderCatalog::new(
            years,
            offerings,
            store.subject_index()?,
            &Rooms::new(store.room_table()?, key.2),
        ));
        // Another version or language of the same year is never asked for
        // again.
        entries.retain(|((y, ..), _)| *y != year);
        if entries.len() >= CATALOG_YEARS {
            entries.remove(0);
        }
        entries.push((key, catalog.clone()));
        Ok((version, catalog))
    }
    fn personal(
        &self,
        catalog: &Arc<FinderCatalog>,
        workspace: &Value,
        content_revision: &str,
        term: &str,
    ) -> Result<Arc<FinderPersonal>, FinderError> {
        let key = (content_revision.to_string(), term.to_owned());
        let mut entries = self.personal.guard();
        if let Some((_, _, personal)) =
            reuse(&mut entries, |(c, k, _)| Arc::ptr_eq(c, catalog) && *k == key)
        {
            return Ok(personal);
        }
        let personal = Arc::new(FinderPersonal::new(workspace, catalog, term)?);
        // Another content revision is never read again, nor the year's
        // replaced catalog; their entries would keep old catalogs alive.
        let year = catalog_year(term).ok();
        entries.retain(|(c, (revision, t), _)| {
            *revision == key.0 && (Arc::ptr_eq(c, catalog) || catalog_year(t).ok() != year)
        });
        if entries.len() >= PERSONAL_TERMS {
            entries.remove(0);
        }
        entries.push((catalog.clone(), key, personal.clone()));
        Ok(personal)
    }
}

/// The workspace fields a finder answer is computed from: what its reads feed,
/// and the study guide's departments and courses, which only the finder
/// computes from.
fn finder_fields() -> BTreeSet<&'static str> {
    let mut fields = loaded_fields(FINDER_READS.iter().copied());
    fields.extend(["departments", "recommendedCourses"]);
    fields
}

fn catalog_year(term: &str) -> Result<u16, FinderError> {
    u16::try_from(Term::parse(term)?.year)
        .map_err(|_| FinderError::InvalidInput("The planner's quarter has no year.".into()))
}

/// Stored offerings each quarter is planned from: Isct-Data's course catalog
/// (`d/8j3ytx`). A search never reads the network.
fn offerings(store: &DataStore, years: &CatalogYears) -> Result<Vec<Value>, DataError> {
    let mut found = Vec::new();
    for year in std::collections::BTreeSet::from(*years) {
        found.extend(
            store.catalog_year(year)?.into_iter().filter(|row| {
                serves(years, row) && row.get("deletedAt").is_none_or(Value::is_null)
            }),
        );
    }
    Ok(found)
}

#[cfg(test)]
impl FinderCache {
    /// The catalog last built or reused, if one is built.
    pub(crate) fn built(&self) -> Option<Arc<FinderCatalog>> {
        self.catalog
            .guard()
            .last()
            .map(|(_, catalog)| catalog.clone())
    }
}

#[cfg(test)]
/// The finder over offerings prepared for this one call; Core keeps them
/// in a [`FinderCache`] instead. The page names no stored data version.
pub(crate) fn finder_page(
    workspace: &Value,
    offerings: Vec<Value>,
    subjects: app_rules::school::subjects::SubjectIndex,
    request: FinderRequest,
) -> Result<FinderPage, FinderError> {
    validate(&request)?;
    let catalog = FinderCatalog::new(
        [request.year; 4],
        offerings,
        subjects,
        &Rooms::new(Arc::default(), ContentLanguage::of(workspace)),
    );
    let personal = FinderPersonal::new(workspace, &catalog, &request.term)?;
    Ok(page(&catalog, &personal, request, (0, ""))?)
}

#[cfg(test)]
#[path = "../tests/read_models__finder.rs"]
mod tests;
