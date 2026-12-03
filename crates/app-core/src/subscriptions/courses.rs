//! Isct-Data's course catalog (`courses/{year}/{group}.json`): every
//! offering of the public syllabus (理工学系) for one academic year, one file
//! per group of offering units. Core stores them as `offerings`, so a
//! search never reads the network (`d/8j3ytx`).
use super::{client::MAX_DATA_BYTES, SubscriptionError};
use crate::locale::Localized;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

/// One course file. Fields the app does not read are ignored, so a field
/// Isct-Data adds later does not break apps that predate it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseFile {
    pub schema_version: u32,
    pub academic_year: i32,
    pub group: CourseGroup,
    pub offerings: Vec<CourseOffering>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CourseGroup {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseOffering {
    /// The syllabus offering id; 教務Web and LMS name the same offering by it.
    pub id: String,
    /// As printed, `ENT.A635(LAC.A635)` included.
    pub code: String,
    pub title: Localized,
    #[serde(default)]
    pub class: Option<String>,
    pub instructors: Vec<Localized>,
    pub units: Vec<String>,
    pub quarters: Vec<u8>,
    pub schedule: Vec<CourseSlot>,
    pub credits: super::Credits,
    pub format: CourseFormat,
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CourseSlot {
    pub kind: String,
    #[serde(default)]
    pub day: Option<u8>,
    #[serde(default)]
    pub periods: Option<(u8, u8)>,
    #[serde(default)]
    pub room: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CourseFormat {
    pub kinds: Vec<String>,
    #[serde(default)]
    pub delivery: Option<String>,
}

/// One file of the year's manifest as a read found it: its index path and
/// hash, its offerings when they were downloaded, or how many it had when
/// the stored copy is still current.
#[derive(Clone, Debug)]
pub struct CourseManifestFile {
    pub source: String,
    pub hash: String,
    pub file: Option<CourseFile>,
    /// Offerings of the stored copy, for a file that was not downloaded.
    pub stored_rows: usize,
}

/// Every course file the index lists for one academic year.
#[derive(Clone, Debug)]
pub struct CourseManifest {
    pub academic_year: i32,
    pub files: Vec<CourseManifestFile>,
}

impl CourseManifest {
    /// Offerings the year has once this manifest is applied.
    pub fn rows(&self) -> usize {
        self.files
            .iter()
            .map(|file| {
                file.file
                    .as_ref()
                    .map_or(file.stored_rows, |file| file.offerings.len())
            })
            .sum()
    }
}

/// A subject code without class or group suffix, as the registry and the
/// study guide print it: `PHY.M204`.
pub(crate) fn subject_code(code: &str) -> bool {
    let Some((prefix, rest)) = code.split_once('.') else {
        return false;
    };
    let rest = rest.as_bytes();
    (2..=4).contains(&prefix.len())
        && prefix.bytes().all(|byte| byte.is_ascii_uppercase())
        && rest.len() == 4
        && rest[0].is_ascii_uppercase()
        && rest[1..].iter().all(u8::is_ascii_digit)
}

/// The subject codes an offering's printed code names: one, or two for a
/// code the syllabus prints as `ENT.A635(LAC.A635)`.
pub(crate) fn printed_codes(code: &str) -> Vec<&str> {
    match code.strip_suffix(')').and_then(|code| code.split_once('(')) {
        Some((first, second)) => vec![first, second],
        None => vec![code],
    }
}

/// The group a course file's path names: `courses/2026/undergraduate-7.json`
/// is `undergraduate-7` of 2026.
pub(crate) fn course_path_group(path: &str, year: i32) -> Option<&str> {
    let rest = path.strip_prefix("courses/")?;
    let (raw_year, file) = rest.split_once('/')?;
    let group = file.strip_suffix(".json")?;
    (raw_year.parse::<i32>().ok()? == year
        && !group.is_empty()
        && group
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
    .then_some(group)
}

pub fn validate_course_file(
    raw: &str,
    year: i32,
    group: &str,
) -> Result<CourseFile, SubscriptionError> {
    if raw.len() > MAX_DATA_BYTES {
        return Err("course file exceeds the size limit".into());
    }
    let file: CourseFile =
        serde_json::from_str(raw).map_err(|e| format!("invalid course file: {e}"))?;
    if file.schema_version != 1 {
        return Err("course file schemaVersion must be 1".into());
    }
    if file.academic_year != year || file.group.id != group {
        return Err("course file does not match its index path".into());
    }
    let prefix = year.to_string();
    let mut ids = HashSet::new();
    for offering in &file.offerings {
        if !crate::catalog::valid_offering(&offering.id)
            || !offering.id.starts_with(&prefix)
            || !ids.insert(offering.id.as_str())
        {
            return Err("course offering id is invalid or duplicated".into());
        }
        if !printed_codes(&offering.code)
            .iter()
            .all(|code| subject_code(code))
        {
            return Err("course offering code is invalid".into());
        }
        if offering
            .title
            .ja
            .as_deref()
            .is_none_or(|ja| ja.trim().is_empty())
            || offering.units.is_empty()
            || offering.quarters.is_empty()
            || offering.quarters.iter().any(|q| !(1..=4).contains(q))
        {
            return Err("course offering title, units or quarters are invalid".into());
        }
        let credits = &offering.credits;
        if [credits.lecture, credits.exercise, credits.lab]
            .iter()
            .any(|amount| !amount.is_finite() || *amount < 0.0)
        {
            return Err("course offering credits are invalid".into());
        }
        for slot in &offering.schedule {
            let periods_valid = slot
                .periods
                .is_none_or(|(from, to)| 1 <= from && from <= to && to <= 14);
            let shape_valid = match slot.kind.as_str() {
                "weekly" => {
                    slot.day.is_some_and(|day| (1..=7).contains(&day)) && slot.periods.is_some()
                }
                "other" => slot
                    .label
                    .as_deref()
                    .is_some_and(|label| !label.trim().is_empty()),
                "on-demand" | "intensive" | "registration-only" | "tba" => true,
                _ => false,
            };
            if !periods_valid || !shape_valid {
                return Err("course offering schedule is invalid".into());
            }
        }
    }
    Ok(file)
}

impl CourseOffering {
    /// The offering as `offerings` stores it (`contracts::Offering`), with
    /// the file it came from so a later version of that file can mark the
    /// rows it no longer lists.
    pub fn row(&self, year: i32, group: &str) -> Value {
        let room = |slot: &CourseSlot| slot.room.as_ref().map(|room| json!({ "ja": room }));
        let schedule: Vec<Value> = self
            .schedule
            .iter()
            .map(|slot| {
                let mut entry = match slot.kind.as_str() {
                    "weekly" => json!({
                        "kind": "weekly",
                        "day": slot.day,
                        "periods": slot.periods.map(|(from, to)| [from, to]),
                    }),
                    // A non-weekly arrangement printed in words; the app knows
                    // two of them by name and keeps the words of the rest.
                    "other" => {
                        let label = slot.label.as_deref().unwrap_or_default();
                        let kind = if label.contains("講究") {
                            "seminar"
                        } else if label.contains("インターンシップ") {
                            "internship"
                        } else {
                            "tba"
                        };
                        json!({ "kind": kind, "label": label })
                    }
                    kind => json!({ "kind": kind }),
                };
                if let Some(room) = room(slot) {
                    entry["room"] = room;
                }
                if slot.kind != "weekly" {
                    if let Some((from, to)) = slot.periods {
                        entry["periods"] = json!([from, to]);
                    }
                }
                entry
            })
            .collect();
        let mut row = json!({
            "id": self.id,
            "year": year,
            "quarters": self.quarters.iter().map(|q| format!("{q}Q")).collect::<Vec<_>>(),
            "code": self.code,
            "title": self.title,
            "instructors": self.instructors,
            "credits": self.credits,
            "instructionLanguage": match self.language.as_deref() {
                Some("ja") => "ja",
                Some("en") => "en",
                _ => "other",
            },
            "format": { "kinds": self.format.kinds },
            "intensive": self.schedule.iter().any(|slot| slot.kind == "intensive"),
            "schedule": schedule,
            "syllabusUrl": crate::catalog::syllabus_url(&self.id, "ja"),
            "units": self.units,
            "sourceKey": format!("reference:courses:{year}:{}", self.id),
            "catalogFile": group,
        });
        if let Some(delivery) = &self.format.delivery {
            row["format"]["delivery"] = json!(delivery);
        }
        if let Some(class) = &self.class {
            row["class"] = json!(class);
        }
        if let Some(unit_code) = unit_code(&self.code) {
            row["unitCode"] = json!(unit_code);
        }
        row
    }
}

/// The unit of the department whose code prefix the offering's code has,
/// for the finder's department condition.
fn unit_code(code: &str) -> Option<String> {
    static UNITS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
        crate::course_query::SyllabusDepartment::all()
            .unwrap_or_default()
            .into_iter()
            .filter(|department| !department.code_prefix.is_empty())
            .map(|department| (department.code_prefix, department.unit_code))
            .collect()
    });
    let prefix = code.split_once('.')?.0;
    UNITS
        .iter()
        .find(|(known, _)| known == prefix)
        .map(|(_, unit)| unit.clone())
}
