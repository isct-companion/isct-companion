//! The conflicts Backup settings ask about (`approach/cloud-record-merge`):
//! fields two devices changed unseen of each other, while the person chose to
//! decide them. The newer value is in use until they do.
use super::{array, text};
use crate::data::StoredConflict;
use serde::Serialize;
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// One question: which value of one field to keep.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    /// The record and field, for `WorkspaceIntent::ResolveSyncConflict`.
    pub table: String,
    pub id: String,
    pub unit: String,
    /// What the record is about: a course's, an assignment's or an event's
    /// name. A setting has none.
    pub subject: Option<String>,
    /// Names the field: `syncConflicts.field.{field}`.
    pub field: String,
    /// The value in use first.
    pub choices: Vec<SyncChoice>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyncChoice {
    pub edit: String,
    pub value: SyncValue,
    /// Changed on this device, else on another.
    pub this_device: bool,
    pub at: String,
}

/// How a value is shown.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SyncValue {
    Text {
        text: String,
    },
    Color {
        color: String,
    },
    /// Worded by the shell: `syncConflicts.value.{name}`.
    Named {
        name: String,
    },
    /// Too much to show in a line: the device and time tell them apart.
    Unshown,
}

/// The name of a field people know, or `None` for one only the app reads,
/// whose newer value stands unasked.
fn field_name(table: &str, id: &str, unit: &str) -> Option<&'static str> {
    let unit = unit.split_once('/').map_or(unit, |(field, item)| {
        if table == "settings" && field == "value" {
            item
        } else {
            field
        }
    });
    if unit == "deletedAt" {
        return Some("deleted");
    }
    if table == "settings" {
        return Some(match id {
            "academicProfile" => match unit {
                "admissionYear" => "admissionYear",
                "studyEnrollments" => "studyStages",
                "teachingPeriods" => "teachingPeriods",
                _ => return None,
            },
            "classGroups" => "classGroup",
            "preference.theme" => "theme",
            "preference.departmentId" => "department",
            "preference.campusMapRoomView" => "mapView",
            "preference.customization.background" => "background",
            key if key.starts_with("preference.notifications.") => "notifications",
            key if key.starts_with("preference.customization.sites.") => "siteStyle",
            _ => return None,
        });
    }
    Some(match unit {
        "title" | "label" => "title",
        "instructor" => "instructor",
        "color" => "color",
        "room" => "room",
        "when" | "day" | "meetings" | "date" => "time",
        "mark" => "mark",
        "exam" => "exam",
        "courseId" if table == "schedule_overrides" => "course",
        "hidden" => "hidden",
        "pinned" => "pinned",
        "lessonLog" => "lesson",
        "credits" => "credits",
        "state" => "planState",
        "enabled" => "enabled",
        "instructionLanguage" => "language",
        _ => return None,
    })
}

fn value(
    field: &str,
    value: Option<&Value>,
    subject: impl Fn(&str) -> Option<String>,
) -> SyncValue {
    let named = |name: &str| SyncValue::Named { name: name.into() };
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return named(match field {
            "hidden" | "pinned" => "off",
            _ => "none",
        });
    };
    match (field, value) {
        ("deleted", Value::Bool(deleted)) => named(if *deleted { "deleted" } else { "kept" }),
        ("siteStyle" | "background", _) => SyncValue::Unshown,
        ("color", Value::String(color)) => SyncValue::Color {
            color: color.clone(),
        },
        (
            "mark" | "theme" | "mapView" | "classGroup" | "planState" | "language",
            Value::String(name),
        ) => named(name),
        ("course" | "department", Value::String(id)) => match subject(id) {
            Some(text) => SyncValue::Text { text },
            None => SyncValue::Unshown,
        },
        (_, Value::Bool(on)) => named(if *on { "on" } else { "off" }),
        (_, Value::String(text)) if text.is_empty() => named("none"),
        (_, Value::String(text)) => SyncValue::Text { text: text.clone() },
        (_, Value::Number(number)) => SyncValue::Text {
            text: number.to_string(),
        },
        ("credits", credits) if credits["credits"].is_number() => SyncValue::Text {
            text: credits["credits"].to_string(),
        },
        ("time" | "exam", time) => {
            let clock = match (text(time, "startTime"), text(time, "endTime")) {
                (Some(start), Some(end)) => Some(format!("{start}–{end}")),
                _ => None,
            };
            let parts: Vec<String> = [
                text(time, "date").map(str::to_owned),
                text(time, "from")
                    .zip(text(time, "to"))
                    .map(|(from, to)| format!("{from} – {to}")),
                clock,
                text(time, "room").map(str::to_owned),
            ]
            .into_iter()
            .flatten()
            .collect();
            if parts.is_empty() {
                SyncValue::Unshown
            } else {
                SyncValue::Text {
                    text: parts.join(" "),
                }
            }
        }
        _ => SyncValue::Unshown,
    }
}

/// The open conflicts, none while the newer value is taken unasked.
pub(super) fn sync_conflicts(workspace: &Value, stored: &[StoredConflict]) -> Vec<SyncConflict> {
    if workspace
        .pointer("/settings/syncConflicts")
        .and_then(Value::as_str)
        != Some("ask")
    {
        return Vec::new();
    }
    let title_of = |collection: &str, id: &str| {
        array(workspace, collection)
            .iter()
            .find(|row| text(row, "id") == Some(id))
            .and_then(|row| text(row, "title"))
            .map(str::to_owned)
    };
    let course = |id: &str| title_of("courses", id);
    let department = |id: &str| {
        crate::course_query::SyllabusDepartment::by_id(id)?
            .name
            .pick(crate::locale::ContentLanguage::of(workspace))
            .map(str::to_owned)
    };
    stored
        .iter()
        .filter_map(|conflict| {
            let row = &conflict.row;
            let id = text(
                row,
                if conflict.table == "settings" {
                    "key"
                } else {
                    "id"
                },
            )?;
            let field = field_name(&conflict.table, id, &conflict.unit)?;
            let own = || {
                text(row, "title")
                    .or_else(|| text(row, "label"))
                    .or_else(|| row.pointer("/base/title").and_then(Value::as_str))
                    .filter(|title| !title.is_empty())
                    .map(str::to_owned)
            };
            let subject = match conflict.table.as_str() {
                "settings" => None,
                "assignment_marks" => {
                    text(row, "assignmentId").and_then(|id| title_of("assignments", id))
                }
                _ => text(row, "courseId")
                    .and_then(course)
                    .or_else(own)
                    .or_else(|| {
                        let (course_id, _) = text(row, "targetKey")?.rsplit_once("-weekly-")?;
                        course(course_id)
                    }),
            };
            Some(SyncConflict {
                table: conflict.table.clone(),
                id: id.to_owned(),
                unit: conflict.unit.clone(),
                subject,
                field: field.to_owned(),
                choices: conflict
                    .choices
                    .iter()
                    .map(|choice| SyncChoice {
                        edit: choice.edit.clone(),
                        value: value(field, choice.value.as_ref(), |id| {
                            if field == "department" {
                                department(id)
                            } else {
                                course(id)
                            }
                        }),
                        this_device: choice.by == conflict.device,
                        at: choice.at.clone(),
                    })
                    .collect(),
            })
        })
        .collect()
}
