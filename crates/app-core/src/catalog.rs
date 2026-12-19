//! The stored offerings the finder searches: Isct-Data's course catalog
//! (`reference_refresh`, `d/8j3ytx`). A search never reads the network.
use crate::data;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Data(#[from] data::DataError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    InvalidInput(String),
}

pub(crate) use adpt_isct::urls::syllabus_url;
pub(crate) use adpt_isct::urls::KYOMU_SEARCH_PATH;
#[cfg(not(feature = "demo"))]
pub(crate) use app_rules::school::syllabus::syllabus_offering;
pub(crate) use app_rules::school::syllabus::valid_offering;

/// Stored offerings for one year.
pub(crate) fn offerings(
    store: &data::DataStore,
    year: u16,
) -> Result<Vec<serde_json::Value>, CatalogError> {
    Ok(store
        .catalog_year(year)?
        .into_iter()
        .filter(|row| {
            row.get("year").and_then(serde_json::Value::as_u64) == Some(u64::from(year))
                && row.get("deletedAt").is_none_or(serde_json::Value::is_null)
        })
        .collect())
}
