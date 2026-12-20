use super::*;
use app_rules::workspace::settings::{legacy_preference_rows, LEGACY_PREFERENCES};

pub(super) fn migrate_legacy_preferences(transaction: &Transaction<'_>) -> Result<(), DataError> {
    if read_setting(transaction, LEGACY_PREFERENCES)?.is_none() {
        return Ok(());
    }
    let local = read_settings_export(transaction)?;
    // Keep the old row readable in a downgrade and fill only missing fields.
    for row in local.iter().flat_map(legacy_preference_rows) {
        if !local.iter().any(|existing| existing["key"] == row["key"]) {
            import_setting(transaction, &row)?;
        }
    }
    Ok(())
}
