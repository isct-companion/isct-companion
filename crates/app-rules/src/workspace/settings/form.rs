//! A form's edit of the settings: the fields the person changed, and whether they
//! changed elsewhere since the form showed them.
use crate::error::RuleError;
use crate::text::merge::{three_way, Changed};
use crate::workspace::records::normalize_optional_nulls;
use serde_json::{Map, Value};

/// Applies to `stored` the fields a form changed from what it was `shown`.
/// Fields the form left alone keep what is stored now; a field changed to
/// another value elsewhere meanwhile is a conflict
/// (`approach/single-commit-path-events`). `current` is `stored` as a form
/// opened now would show it: what this version does not read of it is no change.
pub fn apply_form_edit(
    stored: &mut Value,
    current: &Value,
    shown: &Value,
    edited: &Value,
    label: &str,
) -> Result<(), RuleError> {
    if !shown.is_object() || !edited.is_object() {
        return Err(format!("{label} must be an object").into());
    }
    // A field without a value says the same as null and left out, in the items
    // of a list too.
    let [shown, edited] = [shown, edited].map(|form| {
        let mut form = form.clone();
        normalize_optional_nulls(&mut form);
        form
    });
    let patch = settings_patch(&shown, &edited);
    if !unchanged_since(current, &shown, &patch) {
        return Err(RuleError::conflict(format!(
            "{label} changed elsewhere since the form opened"
        )));
    }
    apply_preferences(stored, Value::Object(patch));
    Ok(())
}

/// Whether no field `patch` writes was changed to another value since the
/// form showed it, including a field that was absent.
fn unchanged_since(current: &Value, shown: &Value, patch: &Map<String, Value>) -> bool {
    patch
        .iter()
        .all(|(key, change)| match (current.get(key), shown.get(key), change) {
            (
                Some(current @ Value::Object(_)),
                Some(shown @ Value::Object(_)),
                Value::Object(change),
            ) => unchanged_since(current, shown, change),
            (current, shown, change) => {
                let mine = Some(change).filter(|change| !change.is_null());
                three_way(&shown, &mine, &current) != Changed::Conflict
            }
        })
}

/// The fields `edited` changed from `shown`, nested: a field it dropped or
/// set to null is null, which clears it (`apply_preferences`).
fn settings_patch(shown: &Value, edited: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let shown = shown.as_object().unwrap_or(&empty);
    let edited = edited.as_object().unwrap_or(&empty);
    let mut patch = Map::new();
    for key in shown.keys().chain(edited.keys()) {
        let change = match (shown.get(key), edited.get(key)) {
            (_, None) => Some(Value::Null),
            (Some(old @ Value::Object(_)), Some(new @ Value::Object(_))) => {
                Some(Value::Object(settings_patch(old, new)))
                    .filter(|nested| nested.as_object().is_some_and(|nested| !nested.is_empty()))
            }
            (old, Some(new)) => (old != Some(new)).then(|| new.clone()),
        };
        if let Some(change) = change {
            patch.insert(key.clone(), change);
        }
    }
    patch
}

/// Stored preference parts are complete snapshots of their fields: a null
/// field was cleared and removes any default or legacy value beneath it.
pub fn apply_preferences(target: &mut Value, part: Value) {
    let (Some(target), Value::Object(part)) = (target.as_object_mut(), part) else {
        return;
    };
    for (key, value) in part {
        if value.is_null() {
            target.remove(&key);
        } else if value.is_object() && target.get(&key).is_some_and(Value::is_object) {
            if let Some(child) = target.get_mut(&key) {
                apply_preferences(child, value);
            }
        } else {
            target.insert(key, value);
        }
    }
}
