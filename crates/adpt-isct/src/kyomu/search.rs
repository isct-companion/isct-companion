//! The official course search's filter choices (科目検索, `PID1_0_1.aspx`).
//!
//! The catalog itself is Isct-Data's public course data; Core no longer
//! reads the search page. A finder keeps the filter choices an earlier
//! version captured from the form, as this type.

#[cfg(feature = "ts")]
use ts_rs::TS;

/// Public search controls captured from the authenticated official form.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct OfficialFilterOption {
    pub id: String,
    pub value: String,
    pub label: String,
    pub family: String,
}
