//! The finder as Core keeps it ready: the catalog and the personal context
//! prepared between searches. The grammar and a page of results are
//! `app_rules::finder`'s.
use super::{schedule, ReadModelError};
use app_infra::lock::Guarded;
use app_local::store::{DataError, DataStore};
use app_rules::{
    error::{Coded, ErrorCode, RuleError},
    finder::{
        page, validate, FinderCatalog, FinderPage, FinderPersonal, FinderRequest, FINDER_READS,
    },
    freshness::reference::academic_year,
    reviews::ReviewFile,
    rooms::Rooms,
    text::locale::ContentLanguage,
    views::query::{WorkspaceQuery, WorkspaceQueryResult},
    workspace::{changes::loaded_fields, dates::Term},
};
use serde_json::Value;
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
/// prepared catalogs of the last two years read are kept, each per catalog
/// version and syllabus language (course reviews search their year's while the
/// finder may show another), and the personal context per catalog, workspace content and term.
///
/// Queries run concurrently with each other and with commits. Each entry is
/// built while its lock is held, so queries that miss together build it
/// once and the later ones reuse it. The two locks are never held together,
/// and a build reads only pooled store connections, which never wait.
#[derive(Default)]
pub(crate) struct FinderCache {
    catalogs: Mutex<Vec<CatalogEntry>>,
    personal: Mutex<Option<PersonalEntry>>,
}
type CatalogEntry = ((u16, [u64; 3], ContentLanguage), Arc<FinderCatalog>);
type PersonalEntry = (Arc<FinderCatalog>, (String, String), Arc<FinderPersonal>);
impl FinderCache {
    pub(crate) fn query(
        &self,
        store: &DataStore,
        request: FinderRequest,
        reviews: Option<&Arc<ReviewFile>>,
    ) -> Result<FinderPage, ReadModelError> {
        let seq = store.commit_seq();
        // Only what a page reads besides the catalog; cached, so each
        // keystroke reads the same view.
        let fields = loaded_fields(FINDER_READS.iter().copied());
        let (workspace, _, content_revision) = store.view(&fields)?;
        let mut page = self.page(store, &workspace, &content_revision, request, reviews)?;
        page.seq = seq;
        Ok(page)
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
        let year = u16::try_from(Term::parse(&term)?.year).map_err(|_| {
            ReadModelError::InvalidInput("The planner's quarter has no year.".into())
        })?;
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
            },
            None,
        )?;
        Ok(())
    }

    fn page(
        &self,
        store: &DataStore,
        workspace: &Value,
        content_revision: &str,
        request: FinderRequest,
        reviews: Option<&Arc<ReviewFile>>,
    ) -> Result<FinderPage, FinderError> {
        validate(&request)?;
        let (catalog_version, catalog) = self.catalog(store, request.year, workspace)?;
        let personal = self.personal(&catalog, workspace, content_revision, &request)?;
        Ok(page(
            &catalog,
            &personal,
            request,
            (catalog_version, content_revision),
            reviews,
        )?)
    }
    /// One year's catalog in the workspace's content language, and its version.
    pub(crate) fn catalog(
        &self,
        store: &DataStore,
        year: u16,
        workspace: &Value,
    ) -> Result<(u64, Arc<FinderCatalog>), DataError> {
        let mut entries = self.catalogs.guard();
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
        if let Some((_, catalog)) = entries.iter().find(|(k, _)| *k == key) {
            return Ok((version, catalog.clone()));
        }
        let offerings = offerings(store, year)?;
        let catalog = Arc::new(FinderCatalog::new(
            offerings,
            store.subject_index()?,
            &Rooms::new(store.room_table()?, key.2),
        ));
        entries.retain(|((kept, ..), _)| *kept != year);
        if entries.len() == 2 {
            entries.remove(0);
        }
        entries.push((key, catalog.clone()));
        Ok((version, catalog))
    }
    /// The catalog of the academic year being viewed.
    pub(crate) fn viewed_catalog(
        &self,
        store: &DataStore,
        workspace: &Value,
    ) -> Result<Arc<FinderCatalog>, DataError> {
        let year = academic_year(workspace).and_then(|year| year.try_into().ok());
        let (_, catalog) = self.catalog(store, year.unwrap_or_default(), workspace)?;
        Ok(catalog)
    }
    fn personal(
        &self,
        catalog: &Arc<FinderCatalog>,
        workspace: &Value,
        content_revision: &str,
        request: &FinderRequest,
    ) -> Result<Arc<FinderPersonal>, FinderError> {
        let key = (content_revision.to_string(), request.term.clone());
        let mut entry = self.personal.guard();
        if let Some((_, _, personal)) = entry
            .as_ref()
            .filter(|(c, k, _)| Arc::ptr_eq(c, catalog) && *k == key)
        {
            return Ok(personal.clone());
        }
        let personal = Arc::new(FinderPersonal::new(workspace, catalog, &request.term)?);
        *entry = Some((catalog.clone(), key, personal.clone()));
        Ok(personal)
    }
}

/// Stored offerings for one year: Isct-Data's course catalog (`d/8j3ytx`). A
/// search never reads the network.
fn offerings(store: &DataStore, year: u16) -> Result<Vec<Value>, DataError> {
    Ok(store
        .catalog_year(year)?
        .into_iter()
        .filter(|row| {
            row.get("year").and_then(Value::as_u64) == Some(u64::from(year))
                && row.get("deletedAt").is_none_or(Value::is_null)
        })
        .collect())
}

#[cfg(test)]
impl FinderCache {
    /// The catalog built last, if any.
    pub(crate) fn built(&self) -> Option<Arc<FinderCatalog>> {
        self.catalogs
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
        offerings,
        subjects,
        &Rooms::new(Arc::default(), ContentLanguage::of(workspace)),
    );
    let personal = FinderPersonal::new(workspace, &catalog, &request.term)?;
    Ok(page(&catalog, &personal, request, (0, ""), None)?)
}

#[cfg(test)]
#[path = "../tests/read_models__finder.rs"]
mod tests;
