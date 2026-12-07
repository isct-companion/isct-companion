use super::*;

/// The winning personal row for a course or assignment, including a deletion.
pub(super) fn effective_overlay<'a>(
    rows: &'a [Value],
    record: &Value,
    id_field: &str,
) -> Option<&'a Value> {
    let id = record.get("id").and_then(Value::as_str)?;
    let source_key = record
        .get("sourceKey")
        .and_then(Value::as_str)
        .unwrap_or(id);
    rows.iter()
        .filter(|row| {
            row.get("sourceKey").and_then(Value::as_str) == Some(source_key)
                || row.get(id_field).and_then(Value::as_str) == Some(id)
        })
        .max_by(|a, b| compare_rows(a, b))
}

/// A course can inherit the newest live colour from another offering of its
/// subject. Choose each offering's effective row before looking at its colour.
pub(super) fn subject_color<'a>(
    rows: &'a [Value],
    course: &Value,
) -> Result<Option<&'a Value>, DataError> {
    let id = string_field(course, "id")?;
    let Some(subject) = course_keys::subject_of(id) else {
        return Ok(None);
    };
    let same_subject = |row: &&Value| {
        row["courseId"]
            .as_str()
            .is_some_and(|other| other != id && course_keys::subject_of(other) == Some(subject))
    };
    let mut winners = std::collections::BTreeMap::<&str, &Value>::new();
    for row in rows.iter().filter(same_subject) {
        let other = string_field(row, "courseId")?;
        if winners
            .get(other)
            .is_none_or(|old| compare_rows(row, old).is_gt())
        {
            winners.insert(other, row);
        }
    }
    Ok(winners
        .into_values()
        .filter(|row| row["deletedAt"].is_null() && row["color"].is_string())
        .max_by(|a, b| compare_rows(a, b))
        .and_then(|row| row.get("color")))
}

/// Revisions belong to a single ID. Among independent IDs that already name
/// one target, keep the most recently edited live row, or the last deletion
/// when all are deleted. This also preserves what existing stores displayed.
fn compare_rows(a: &Value, b: &Value) -> std::cmp::Ordering {
    a["deletedAt"]
        .is_null()
        .cmp(&b["deletedAt"].is_null())
        .then_with(|| updated_at(a).ok().cmp(&updated_at(b).ok()))
        .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
}

pub(super) fn updated_at(row: &Value) -> Result<DateTime<chrono::FixedOffset>, DataError> {
    DateTime::parse_from_rfc3339(string_field(row, "updatedAt")?)
        .map_err(|_| DataError::from("overlay updatedAt must be RFC 3339"))
}

/// A local edit to the chosen alias must stay visible if its writer's clock
/// was ahead of this device, including during a restore.
pub(super) fn edited_after(previous: &Value) -> Result<String, DataError> {
    let prior = updated_at(previous)?;
    let next = crate::clock::now().max(prior.to_utc() + chrono::Duration::milliseconds(1));
    Ok(next.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Groups the physical rows of a backup or a rebuilt lookup by logical target.
pub(super) fn winners_by_target(
    table: &str,
    rows: Vec<Value>,
) -> Result<std::collections::BTreeMap<String, Value>, DataError> {
    let mut winners = std::collections::BTreeMap::new();
    for row in rows {
        let key = match table {
            "schedule_overrides" => super::schedule_overrides::target_key(&row)?,
            "course_overrides" if row["courseId"].is_string() => string_field(&row, "courseId")?,
            _ => string_field(&row, "sourceKey")?,
        };
        let wins = |old: &Value| {
            if table == "schedule_overrides" {
                cloud_merge::compare(&row, old).is_gt()
            } else {
                compare_rows(&row, old).is_gt()
            }
        };
        if winners.get(key).is_none_or(wins) {
            winners.insert(key.to_owned(), row);
        }
    }
    Ok(winners)
}

impl WorkspaceWrite<'_, '_> {
    /// Reuse the winning physical row (including a tombstone) and give new
    /// overlays the same ID on every device. Aliases can leave several rows
    /// for a logical target; the view and writer use the same total order.
    pub(crate) fn overlay_id(&self, table: &str, record: &Value) -> Result<String, DataError> {
        if let Some(id) = record["overlayId"].as_str() {
            return Ok(id.to_owned());
        }
        let id = string_field(record, "id")?;
        let key = if table == "course_overrides" {
            course_keys::external_of(self.transaction, id)?
        } else {
            record["sourceKey"].as_str().unwrap_or(id).to_owned()
        };
        Ok(format!("{table}:{key}"))
    }
}
