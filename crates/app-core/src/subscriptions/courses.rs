//! Isct-Data's course catalog (`courses/{year}/{group}.json`): every
//! offering of the public syllabus (理工学系) for one academic year, one file
//! per group of offering units. Core stores them as `offerings`, so a
//! search never reads the network (`d/8j3ytx`).
use crate::locale::Localized;
use serde::Deserialize;
use serde_json::{json, Value};

/// One course file. Fields the app does not read are ignored, so a field
/// Isct-Data adds later does not break apps that predate it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CourseFile {
    pub group: CourseGroup,
    pub offerings: Vec<CourseOffering>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct CourseGroup {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CourseOffering {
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
    pub credits: super::feeds::Credits,
    pub format: CourseFormat,
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct CourseSlot {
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
pub(crate) struct CourseFormat {
    pub kinds: Vec<String>,
    #[serde(default)]
    pub delivery: Option<String>,
}

/// One file of the year's manifest as a read found it: its index path and
/// hash, its offerings when they were downloaded, or how many it had when
/// the stored copy is still current.
#[derive(Clone, Debug)]
pub(crate) struct CourseManifestFile {
    pub source: String,
    pub hash: String,
    pub file: Option<CourseFile>,
    /// Offerings of the stored copy, for a file that was not downloaded.
    pub stored_rows: usize,
}

/// Every course file the index lists for one academic year.
#[derive(Clone, Debug)]
pub(crate) struct CourseManifest {
    pub academic_year: i32,
    pub files: Vec<CourseManifestFile>,
}

impl CourseManifest {
    /// Offerings the year has once this manifest is applied.
    pub(crate) fn rows(&self) -> usize {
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
pub(super) fn course_path_group(path: &str) -> Option<&str> {
    path.rsplit_once('/')?.1.strip_suffix(".json")
}

impl CourseOffering {
    /// The offering as `offerings` stores it (`contracts::Offering`), with
    /// the file it came from so a later version of that file can mark the
    /// rows it no longer lists.
    pub(crate) fn row(&self, year: i32, group: &str) -> Value {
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
    let prefix = code.split_once('.')?.0;
    crate::course_query::SyllabusDepartment::all()
        .iter()
        .find(|department| department.code_prefix == prefix)
        .map(|department| department.unit_code.clone())
}
