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

#[cfg(any(test, not(feature = "demo")))]
pub(crate) use adpt_isct::urls::syllabus_url;
pub(crate) use adpt_isct::urls::KYOMU_SEARCH_PATH;
#[cfg(not(feature = "demo"))]
use adpt_isct::urls::SYLLABUS_ORIGIN;

/// The offering a シラバス link names, by its `jwc` query value or its last
/// path segment. Offering IDs contain nine digits.
#[cfg(not(feature = "demo"))]
pub(crate) fn syllabus_offering(url: &str) -> Option<String> {
    let url = url::Url::parse(url)
        .ok()
        .filter(|url| url.origin().ascii_serialization() == SYLLABUS_ORIGIN)?;
    url.query_pairs()
        .find(|(key, _)| key == "jwc")
        .map(|(_, value)| value.into_owned())
        .or_else(|| url.path_segments()?.next_back().map(str::to_string))
        .filter(|id| valid_offering(id))
}

/// Offering ids are nine digits, the first four the academic year.
pub(crate) fn valid_offering(id: &str) -> bool {
    id.len() == 9 && id.bytes().all(|byte| byte.is_ascii_digit())
}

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
