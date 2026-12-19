//! The finder as Core keeps it ready: the catalog and the personal context
//! prepared between searches. The grammar and a page of results are
//! `app_rules::finder`'s.
#[cfg(feature = "agent")]
pub(crate) use app_rules::finder::chosen_department;
#[cfg(feature = "ts")]
pub use app_rules::finder::declarations;
pub(crate) use app_rules::finder::FINDER_READS;
use app_rules::finder::{page, validate, FinderCatalog, FinderPersonal};
pub use app_rules::finder::{FinderPage, FinderRequest};
#[cfg(test)]
pub(crate) use app_rules::school::departments::SyllabusDepartment;

use app_rules::error::RuleError;
use app_rules::rooms::Rooms;
use app_rules::text::locale::ContentLanguage;
use serde_json::Value;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, thiserror::Error)]
pub enum FinderError {
    #[error("{0}")]
    InvalidInput(String),
    #[error(transparent)]
    Schedule(#[from] RuleError),
    #[error(transparent)]
    Data(#[from] crate::data::DataError),
    #[error("Course finder data is invalid: {0}")]
    Compatibility(#[from] serde_json::Error),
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
    catalog: Mutex<Option<CatalogEntry>>,
    personal: Mutex<Option<PersonalEntry>>,
}
type CatalogEntry = ((u16, [u64; 3], ContentLanguage), Arc<FinderCatalog>);
type PersonalEntry = (Arc<FinderCatalog>, (String, String), Arc<FinderPersonal>);
impl FinderCache {
    pub(crate) fn page(
        &self,
        store: &crate::data::DataStore,
        workspace: &Value,
        content_revision: &str,
        request: FinderRequest,
    ) -> Result<FinderPage, FinderError> {
        validate(&request)?;
        let (catalog_version, catalog) = self.catalog(store, request.year, workspace)?;
        let personal = self.personal(&catalog, workspace, content_revision, &request)?;
        Ok(page(
            &catalog,
            &personal,
            request,
            (catalog_version, content_revision),
        )?)
    }
    fn catalog(
        &self,
        store: &crate::data::DataStore,
        year: u16,
        workspace: &Value,
    ) -> Result<(u64, Arc<FinderCatalog>), FinderError> {
        let mut entry = lock(&self.catalog);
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
        if let Some((_, catalog)) = entry.as_ref().filter(|(k, _)| *k == key) {
            return Ok((version, catalog.clone()));
        }
        let offerings = crate::catalog::offerings(store, year).map_err(|error| match error {
            crate::catalog::CatalogError::Data(error) => FinderError::Data(error),
            crate::catalog::CatalogError::Json(error) => FinderError::Compatibility(error),
            crate::catalog::CatalogError::InvalidInput(message) => {
                FinderError::InvalidInput(message)
            }
        })?;
        let catalog = Arc::new(FinderCatalog::new(
            offerings,
            store.subject_index()?,
            &Rooms::new(store.room_table()?, key.2),
        ));
        *entry = Some((key, catalog.clone()));
        Ok((version, catalog))
    }
    fn personal(
        &self,
        catalog: &Arc<FinderCatalog>,
        workspace: &Value,
        content_revision: &str,
        request: &FinderRequest,
    ) -> Result<Arc<FinderPersonal>, FinderError> {
        let key = (content_revision.to_string(), request.term.clone());
        let mut entry = lock(&self.personal);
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
#[cfg(test)]
impl FinderCache {
    /// The catalog a search would reuse now, if one is built.
    pub(crate) fn built(&self) -> Option<Arc<FinderCatalog>> {
        lock(&self.catalog)
            .as_ref()
            .map(|(_, catalog)| catalog.clone())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
    Ok(page(&catalog, &personal, request, (0, ""))?)
}

#[cfg(test)]
#[path = "../tests/course_query.rs"]
mod tests;
