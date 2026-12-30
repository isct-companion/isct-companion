use super::versioned::{put_changed, records};
use super::*;
use app_rules::workspace::contracts::{FolderFile, Material};
use app_rules::workspace::school_records::LmsCourseRecord;

impl DataStore {
    pub fn lms_material_for_url(&self, url: &str) -> Result<Option<Value>, DataError> {
        let mut found = records::<Material>(
            &*self.open()?,
            "WHERE t.missing_since IS NULL AND t.deleted_at IS NULL
               AND (t.url=?1 OR t.resource_url=?1) LIMIT 1",
            [url],
        )?;
        Ok(found.pop().map(serde_json::to_value).transpose()?)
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
        self.update_lms_item(cmid, source_url, |item| {
            let resolved = Some(resource_url.to_owned());
            let changed = item.resource_url != resolved;
            item.resource_url = resolved;
            changed
        })
    }

    /// Keeps a folder's resolved file list on its material, so reopening it
    /// needs no LMS request. A later crawl keeps it until a new read replaces it.
    pub fn update_lms_folder_files(
        &self,
        cmid: u64,
        source_url: &str,
        files: &[FolderFile],
    ) -> Result<bool, DataError> {
        self.update_lms_item(cmid, source_url, |item| {
            let changed = item.folder_files.as_deref() != Some(files);
            item.folder_files = Some(files.to_vec());
            changed
        })
    }

    /// Stores what `resolve` finds out about the live LMS material `cmid`, as
    /// a versioned change. It says whether anything changed; nothing is
    /// written otherwise.
    fn update_lms_item(
        &self,
        cmid: u64,
        source_url: &str,
        resolve: impl FnOnce(&mut Material) -> bool,
    ) -> Result<bool, DataError> {
        self.write(Some(WorkspaceChangeSource::SchoolPull), |transaction| {
            let live = "WHERE t.cmid=?1 AND t.missing_since IS NULL LIMIT 1";
            let Some(mut item) = records::<Material>(transaction, live, [cmid])?.pop() else {
                return Ok(false);
            };
            if item.url.as_deref() != Some(source_url) || !resolve(&mut item) {
                return Ok(false);
            }
            let timestamp = now();
            item.meta.rev += 1;
            item.meta.updated_at = timestamp.clone();
            item.meta.updated_by = "lms".into();
            item.meta.deleted_at = None;
            item.last_seen_at = Some(timestamp);
            put_changed(transaction, item)?;
            Ok(true)
        })
    }
}

/// The stored record of one LMS course.
pub fn lms_course(connection: &Connection, lms_id: i64) -> Result<Option<Value>, DataError> {
    let mut courses = records::<LmsCourseRecord>(connection, "WHERE t.lms_id=?1", [lms_id])?;
    Ok(courses.pop().map(serde_json::to_value).transpose()?)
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
    for mut item in records::<Material>(connection, "WHERE t.lms_course_id=?1", [lms_id])? {
        let stripped = item.forum_posts.take().is_some()
            | item.body_html.take().is_some()
            | item.resource_url.take().is_some()
            | item.folder_files.take().is_some();
        if stripped {
            item.meta.rev += 1;
            item.meta.updated_at = now.to_rfc3339();
            put_changed(connection, item)?;
        }
    }
    for mut course in records::<LmsCourseRecord>(connection, "WHERE t.lms_id=?1", [lms_id])? {
        let mut stripped = false;
        for section in &mut course.sections {
            stripped |= section.body_html.take().is_some();
        }
        if stripped {
            course.meta.rev += 1;
            course.meta.updated_at = now.to_rfc3339();
            put_changed(connection, course)?;
        }
    }
    Ok(())
}
