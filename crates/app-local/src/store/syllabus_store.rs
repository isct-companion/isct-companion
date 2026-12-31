//! Isct-Data's structured syllabi as published: the list of a year's files and
//! the files of the courses opened on this device, one cache row each. A
//! cache reset drops them, and a file is downloaded again when it is opened.

use super::*;
use chrono::{DateTime, Utc};

/// One stored file.
#[derive(Clone, Debug, PartialEq)]
pub struct SyllabusFile {
    pub hash: String,
    /// When it was last known to be the published one.
    pub checked_at: DateTime<Utc>,
    pub data: Value,
}

impl DataStore {
    /// The stored copy of the file published at `source`.
    pub fn syllabus_file(&self, source: &str) -> Result<Option<SyllabusFile>, DataError> {
        let row: Option<(String, String, String)> = self
            .open()?
            .query_row(
                "SELECT hash, checked_at, data FROM syllabus_files WHERE source=?1",
                [source],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        row.map(|(hash, checked_at, data)| {
            Ok(SyllabusFile {
                hash,
                checked_at: checked_at
                    .parse()
                    .map_err(|_| DataError::storage("A stored syllabus file has no valid time."))?,
                data: serde_json::from_str(&data)?,
            })
        })
        .transpose()
    }

    /// Whether the catalog says the school has not written this offering's
    /// syllabus. An offering it does not list, or listed before it said so,
    /// is not known to have none.
    pub fn syllabus_unwritten(&self, offering: &str) -> Result<bool, DataError> {
        Ok(self
            .catalog_offering(offering)?
            .is_some_and(|offering| offering.syllabus_written == Some(false)))
    }

    /// Stores the file published at `source`, replacing its earlier copy.
    pub fn put_syllabus_file(&self, source: &str, file: &SyllabusFile) -> Result<(), DataError> {
        self.write(None, |transaction| {
            transaction.execute(
                "INSERT OR REPLACE INTO syllabus_files(source, hash, checked_at, data)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    source,
                    file.hash,
                    file.checked_at.to_rfc3339(),
                    serde_json::to_string(&file.data)?
                ],
            )?;
            Ok(())
        })
    }
}
