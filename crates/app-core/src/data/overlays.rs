use super::*;
use app_rules::workspace::records::string_field;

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
