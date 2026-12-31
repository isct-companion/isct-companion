use super::*;
use app_rules::workspace::contracts::ScheduledTask;
use app_rules::workspace::dates::japan_today;
use app_rules::workspace::initial::initial_document;

pub(super) fn now() -> String {
    app_infra::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The settings, the profile and the terms of a first launch, as they are
/// stored.
pub(super) fn empty_document() -> Value {
    let today = japan_today(app_infra::clock::now());
    initial_document(today, &Uuid::new_v4().to_string())
}

/// Device identity, settings and built-in tasks a new or reset database needs.
pub(super) fn ensure_defaults_in(transaction: &Transaction<'_>) -> Result<(), DataError> {
    let existing_device_id = read_setting(transaction, "deviceId")?;
    let defaults = empty_document();
    let device_id = existing_device_id
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or(string_field(&defaults, "deviceId")?);
    if existing_device_id.is_none() {
        for key in [
            "deviceId",
            "selectedTerm",
            "terms",
            "academicProfile",
            "classGroups",
            "importStatus",
            "syncStatus",
            "logs",
        ] {
            if let Some(value) = defaults.get(key) {
                // A default, which is no one's edit: its first revision.
                write_setting(
                    transaction,
                    &json!({"key": key, "value": value, "source": "user", "rev": 1,
                        "updatedAt": now(), "updatedBy": device_id}),
                )?;
            }
        }
        // Synced preferences start as the defaults, with no record.
        let (_, device, cloud) = settings_parts(&defaults["settings"]);
        save_setting(transaction, "devicePreferences", &device, device_id)?;
        save_setting(transaction, "cloud", &cloud, device_id)?;
    }
    retire_builtin_refresh_tasks(transaction, device_id)?;
    user_document::ensure(transaction)
}

/// The built-in reference, LMS and school refresh tasks retired: the
/// planner reads that data on its own (`the job engine`). A device on an
/// earlier version shows a stored one with a switch that nothing behind it
/// follows, so it is deleted.
fn retire_builtin_refresh_tasks(
    transaction: &Transaction<'_>,
    device_id: &str,
) -> Result<(), DataError> {
    for mut task in user_tables::all::<ScheduledTask>(transaction)? {
        let retired =
            matches!(task.action.as_str(), "reference-refresh" | "lms-refresh" | "school-refresh");
        if !retired || task.is_deleted() {
            continue;
        }
        let now = defaults::now();
        task.meta.deleted_at = Some(now.clone());
        task.meta.rev += 1;
        task.meta.updated_at = now;
        task.meta.updated_by = device_id.to_owned();
        record::upsert(transaction, &task)?;
    }
    Ok(())
}
