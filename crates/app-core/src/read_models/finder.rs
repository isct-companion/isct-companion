//! The finder as Core keeps it ready: the catalog and the personal context
//! prepared between searches. The grammar and a page of results are
//! `app_rules::finder`'s.
use super::{schedule, ReadModelError};
use app_infra::lock::Guarded;
use app_local::store::{DataError, DataStore};
use app_rules::{
    error::{Coded, ErrorCode, RuleError},
    finder::{
        finder_fields, page, validate, FinderCatalog, FinderPage, FinderPersonal, FinderRequest,
    },
    rooms::Rooms,
    text::locale::ContentLanguage,
    views::query::{WorkspaceQuery, WorkspaceQueryResult},
    workspace::{contracts::Workspace, dates::Term},
};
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
/// Queries run concurrently with each other and with commits. Each entry is
/// built while its lock is held, so queries that miss together build it
/// once and the later ones reuse it. The two locks are never held together,
/// and a build reads only pooled store connections, which never wait.
#[derive(Default)]
pub(crate) struct FinderCache {
    catalog: Mutex<Option<BuiltCatalog>>,
    personal: Mutex<Option<BuiltPersonal>>,
}

struct BuiltCatalog {
    from: CatalogSource,
    catalog: Arc<FinderCatalog>,
}

/// What a prepared catalog was built from.
#[derive(PartialEq)]
struct CatalogSource {
    year: u16,
    version: u64,
    subjects: u64,
    rooms: u64,
    language: ContentLanguage,
}

struct BuiltPersonal {
    catalog: Arc<FinderCatalog>,
    content_revision: String,
    term: String,
    personal: Arc<FinderPersonal>,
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
        )?;
        Ok(())
    }

    fn page(
        &self,
        store: &DataStore,
        workspace: &Workspace,
        content_revision: &str,
        request: FinderRequest,
    ) -> Result<FinderPage, FinderError> {
        validate(&request)?;
        let (catalog_version, catalog) = self.catalog(store, request.year, workspace)?;
        let personal = self.personal(&catalog, workspace, content_revision, &request)?;
        Ok(page(&catalog, &personal, request, (catalog_version, content_revision))?)
    }

    fn catalog(
        &self,
        store: &DataStore,
        year: u16,
        workspace: &Workspace,
    ) -> Result<(u64, Arc<FinderCatalog>), FinderError> {
        let mut entry = self.catalog.guard();
        // Read under the lock, so a query that waited for a build sees that
        // build's version or a newer one. The version is read before the
        // rows: a commit in between moves it again, so newer rows are never
        // kept under an older version.
        let from = CatalogSource {
            year,
            version: store.catalog_version(),
            subjects: store.subject_version(),
            rooms: store.room_table_version(),
            language: workspace.settings.language(),
        };
        let version = from.version;
        if let Some(built) = entry.as_ref().filter(|built| built.from == from) {
            return Ok((version, built.catalog.clone()));
        }
        // Isct-Data's course catalog as stored (`d/8j3ytx`). A search never
        // reads the network.
        let catalog = Arc::new(FinderCatalog::new(
            store.catalog_year(year)?,
            store.subject_index()?,
            &Rooms::new(store.room_table()?, from.language),
        ));
        *entry = Some(BuiltCatalog { from, catalog: catalog.clone() });
        Ok((version, catalog))
    }

    fn personal(
        &self,
        catalog: &Arc<FinderCatalog>,
        workspace: &Workspace,
        content_revision: &str,
        request: &FinderRequest,
    ) -> Result<Arc<FinderPersonal>, FinderError> {
        let mut entry = self.personal.guard();
        let same = |built: &&BuiltPersonal| {
            Arc::ptr_eq(&built.catalog, catalog)
                && built.content_revision == content_revision
                && built.term == request.term
        };
        if let Some(built) = entry.as_ref().filter(same) {
            return Ok(built.personal.clone());
        }
        let personal = Arc::new(FinderPersonal::new(workspace, catalog, &request.term)?);
        *entry = Some(BuiltPersonal {
            catalog: catalog.clone(),
            content_revision: content_revision.to_owned(),
            term: request.term.clone(),
            personal: personal.clone(),
        });
        Ok(personal)
    }
}

#[cfg(test)]
impl FinderCache {
    /// The catalog a search would reuse now, if one is built.
    pub(crate) fn built(&self) -> Option<Arc<FinderCatalog>> {
        self.catalog
            .guard()
            .as_ref()
            .map(|built| built.catalog.clone())
    }
}

#[cfg(test)]
/// The finder over offerings prepared for this one call; Core keeps them
/// in a [`FinderCache`] instead. The page names no stored data version.
pub(crate) fn finder_page(
    workspace: &Workspace,
    offerings: Vec<app_rules::workspace::contracts::Offering>,
    subjects: app_rules::school::subjects::SubjectIndex,
    request: FinderRequest,
) -> Result<FinderPage, FinderError> {
    validate(&request)?;
    let catalog = FinderCatalog::new(
        offerings,
        subjects,
        &Rooms::new(Arc::default(), workspace.settings.language()),
    );
    let personal = FinderPersonal::new(workspace, &catalog, &request.term)?;
    Ok(page(&catalog, &personal, request, (0, ""))?)
}

#[cfg(test)]
#[path = "../tests/read_models__finder.rs"]
mod tests;
