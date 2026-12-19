use super::*;
use app_rules::workspace::contracts::FolderFile;
use app_rules::workspace::versions::content_hash;

impl DataStore {
    pub fn lms_material_for_url(&self, url: &str) -> Result<Option<Value>, DataError> {
        let connection = self.open()?;
        let raw: Option<String> = connection
            .query_row(
                "SELECT value FROM lms_items
                 WHERE missing_since IS NULL AND deleted_at IS NULL
                   AND (url=?1 OR resource_url=?1)
                 LIMIT 1",
                [url],
                |row| row.get(0),
            )
            .optional()
            .map_err(DataError::from)?;
        raw.map(|raw| {
            serde_json::from_str(&raw)
                .map_err(|_| DataError::storage("LMS material contains invalid JSON"))
        })
        .transpose()
    }

    /// Store a resolved resource URL exactly like an LMS ingest update:
    /// unchanged content keeps its revision, while a changed remote URL gets
    /// one new version. Local cache paths never enter the database.
    pub fn update_lms_resource_url(
        &self,
        cmid: u64,
        source_url: &str,
        resource_url: &str,
    ) -> Result<bool, DataError> {
        self.update_lms_item_detail(
            cmid,
            source_url,
            "resourceUrl",
            Value::String(resource_url.into()),
        )
    }

    /// Keeps a folder's resolved file list on its material, so reopening it
    /// needs no LMS request. A later crawl keeps it until a new read replaces it.
    pub fn update_lms_folder_files(
        &self,
        cmid: u64,
        source_url: &str,
        files: &[FolderFile],
    ) -> Result<bool, DataError> {
        let files = serde_json::to_value(files).map_err(DataError::from)?;
        self.update_lms_item_detail(cmid, source_url, "folderFiles", files)
    }

    /// Writes one resolved detail onto a live LMS material, as a versioned
    /// change; an unchanged value is not rewritten.
    pub(super) fn update_lms_item_detail(
        &self,
        cmid: u64,
        source_url: &str,
        key: &str,
        detail: Value,
    ) -> Result<bool, DataError> {
        self.write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
        let stored: Option<(String, String, u64)> = transaction
            .query_row(
                "SELECT id,value,rev FROM lms_items WHERE cmid=?1 AND missing_since IS NULL LIMIT 1",
                [cmid as i64],
                |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? as u64)),
            )
            .optional()
            .map_err(DataError::from)?;
        let Some((id, raw, revision)) = stored else {
            return Ok(false);
        };
        let mut value: Value = serde_json::from_str(&raw)
            .map_err(|_| DataError::storage("LMS material contains invalid JSON"))?;
        if value.get("url").and_then(Value::as_str) != Some(source_url) {
            return Ok(false);
        }
        if value.get(key) == Some(&detail) {
            return Ok(false);
        }
        value[key] = detail;
        let timestamp = now();
        let next_revision = revision + 1;
        value["rev"] = next_revision.into();
        value["updatedAt"] = timestamp.clone().into();
        value["updatedBy"] = "lms".into();
        value["source"] = json!({"provider":"lms"});
        value["lastSeenAt"] = timestamp.clone().into();
        let mut content = value.clone();
        if let Some(object) = content.as_object_mut() {
            for key in [
                "rev",
                "updatedAt",
                "updatedBy",
                "source",
                "lastSeenAt",
                "missingSince",
                "deletedAt",
            ] {
                object.remove(key);
            }
        }
        let hash = content_hash(&content)?;
        transaction
            .execute(
                "UPDATE lms_items SET value=?2,hash=?3,updated_at=?4,updated_by='lms',
                 rev=?5,source='lms',last_seen_at=?4,missing_since=NULL,deleted_at=NULL WHERE id=?1",
                params![
                    id,
                    serde_json::to_string(&value).map_err(DataError::from)?,
                    hash,
                    timestamp,
                    next_revision as i64
                ],
            )
            .map_err(DataError::from)?;
        Ok(true)
        })
    }
}

/// The stored record of one LMS course; none when it is not readable JSON.
pub fn lms_course(connection: &Connection, lms_id: i64) -> Result<Option<Value>, DataError> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM lms_courses WHERE lms_id=?1",
            [lms_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(DataError::from)?;
    Ok(raw.and_then(|raw| serde_json::from_str(&raw).ok()))
}

/// Removes page bodies, resource links and folder listings of one course's
/// modules, and the bodies of its sections. Titles, structure and
/// assignments stay. The caller invalidates the course's key in the same
/// transaction (`sync_state::invalidate`).
pub fn strip_lms_course(
    connection: &Connection,
    lms_id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), DataError> {
    for (id, mut value) in course_rows(
        connection,
        "SELECT id,value FROM lms_items WHERE lms_course_id=?1",
        lms_id,
    )? {
        let mut stripped = value
            .as_object_mut()
            .and_then(|item| item.remove("forumPosts"))
            .is_some();
        for field in ["bodyHtml", "resourceUrl", "folderFiles"] {
            if let Some(slot) = value.get_mut(field).filter(|slot| !slot.is_null()) {
                *slot = Value::Null;
                stripped = true;
            }
        }
        if stripped {
            rewrite_stripped(connection, "lms_items", &id, value, now)?;
        }
    }
    for (id, mut value) in course_rows(
        connection,
        "SELECT id,value FROM lms_courses WHERE lms_id=?1",
        lms_id,
    )? {
        let mut stripped = false;
        for section in value
            .get_mut("sections")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            stripped |= section
                .as_object_mut()
                .and_then(|section| section.remove("bodyHtml"))
                .is_some();
        }
        if stripped {
            rewrite_stripped(connection, "lms_courses", &id, value, now)?;
        }
    }
    Ok(())
}

fn course_rows(
    connection: &Connection,
    sql: &str,
    lms_id: i64,
) -> Result<Vec<(String, Value)>, DataError> {
    let mut statement = connection.prepare(sql).map_err(DataError::from)?;
    let rows = statement
        .query_map([lms_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(DataError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(DataError::from)?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, raw)| Some((id, serde_json::from_str(&raw).ok()?)))
        .collect())
}

/// Stores a stripped row with a new revision and the hash of its new
/// content, so the next complete read writes the details back instead of
/// matching the hash of the content gc removed.
fn rewrite_stripped(
    connection: &Connection,
    table: &str,
    id: &str,
    mut value: Value,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), DataError> {
    let timestamp = now.to_rfc3339();
    let revision = value.get("rev").and_then(Value::as_u64).unwrap_or(0) + 1;
    if let Some(object) = value.as_object_mut() {
        object.insert("rev".into(), revision.into());
        object.insert("updatedAt".into(), timestamp.clone().into());
    }
    let mut content = value.clone();
    if let Some(object) = content.as_object_mut() {
        for key in [
            "rev",
            "updatedAt",
            "updatedBy",
            "source",
            "lastSeenAt",
            "missingSince",
            "deletedAt",
        ] {
            object.remove(key);
        }
    }
    connection
        .execute(
            &format!("UPDATE {table} SET value=?2,hash=?3,updated_at=?4,rev=?5 WHERE id=?1"),
            params![
                id,
                serde_json::to_string(&value).map_err(DataError::from)?,
                content_hash(&content)?,
                timestamp,
                revision as i64,
            ],
        )
        .map_err(DataError::from)?;
    Ok(())
}
