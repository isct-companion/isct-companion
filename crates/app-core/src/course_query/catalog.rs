use super::IndexedCourse;
use crate::locale::{ContentLanguage, Localized};
use crate::rooms::Rooms;
#[cfg(not(feature = "demo"))]
use crate::schedule::text_or_empty as text;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct FinderDepartment {
    pub id: String,
    /// Its name in the content language.
    pub name: String,
    pub unit_code: String,
    #[serde(default)]
    pub code_prefix: String,
    #[serde(default)]
    pub scope: Option<String>,
    /// Both names, either of which a typed word may name.
    #[serde(skip)]
    pub(crate) names: Localized,
}
/// One department as the syllabus lists it (`departments.json`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyllabusDepartment {
    pub id: String,
    pub name: Localized,
    pub(crate) unit_code: String,
    #[serde(default)]
    pub(crate) code_prefix: String,
    #[serde(default)]
    pub scope: Option<String>,
}
impl SyllabusDepartment {
    /// Every department in `departments.json`, parsed once. The file ships
    /// inside the binary, so a table that does not parse is a build defect
    /// the courses-and-eligibility suite catches; it reads as empty here.
    pub(crate) fn all() -> &'static [Self] {
        static DEPARTMENTS: std::sync::OnceLock<Vec<SyllabusDepartment>> =
            std::sync::OnceLock::new();
        DEPARTMENTS.get_or_init(|| {
            serde_json::from_str(include_str!("departments.json")).unwrap_or_default()
        })
    }
    /// The department a stored `settings.departmentId` names. Ids are the
    /// table's own; nothing else is ever stored (`validate_department`).
    pub(crate) fn by_id(id: &str) -> Option<&'static Self> {
        Self::all().iter().find(|department| department.id == id)
    }
    pub(super) fn shown(&self, language: ContentLanguage) -> FinderDepartment {
        let name = self
            .name
            .pick(language)
            .map_or_else(|| self.id.clone(), str::to_owned);
        FinderDepartment {
            id: self.id.clone(),
            name,
            unit_code: self.unit_code.clone(),
            code_prefix: self.code_prefix.clone(),
            scope: self.scope.clone(),
            names: self.name.clone(),
        }
    }
}

/// The finder key for the department `id`: the id itself, the same in
/// every language, so a key never shows one language's name in another
/// (`conditions::word`).
pub(crate) fn department_key(id: &str) -> Option<String> {
    SyllabusDepartment::by_id(id).map(|department| department.id.clone())
}

/// Isct-Data's subject registry as the finder matches with it: which
/// subject a printed code belongs to, merges followed, and every code of a
/// subject (`d/ty6xqz`). Codes only find subjects; offerings stay apart.
#[derive(Clone, Debug, Default)]
pub(crate) struct SubjectIndex {
    subject_of: HashMap<String, String>,
    codes_of: HashMap<String, Vec<String>>,
}

/// The subject `id` stands for once every `mergedInto` is followed
/// (`d/ty6xqz`); `merged_into` answers one step. The registry refuses loops;
/// the bound keeps a bad copy finite.
pub(crate) fn follow_merges<E>(
    id: String,
    mut merged_into: impl FnMut(&str) -> Result<Option<String>, E>,
) -> Result<String, E> {
    let mut id = id;
    for _ in 0..64 {
        match merged_into(&id)? {
            Some(next) => id = next,
            None => break,
        }
    }
    Ok(id)
}

impl SubjectIndex {
    /// From the registry's subjects (id and the subject it was merged
    /// into) and its codes (code and subject id).
    pub(crate) fn new(
        subjects: Vec<(String, Option<String>)>,
        codes: Vec<(String, String)>,
    ) -> Self {
        let merged: HashMap<String, String> = subjects
            .into_iter()
            .filter_map(|(id, into)| Some((id, into?)))
            .collect();
        let canonical = |id: String| {
            follow_merges(id, |id| {
                Ok::<_, std::convert::Infallible>(merged.get(id).cloned())
            })
            .unwrap_or_else(|never| match never {})
        };
        let mut index = Self::default();
        for (code, subject) in codes {
            let subject = canonical(subject);
            index
                .codes_of
                .entry(subject.clone())
                .or_default()
                .push(code.clone());
            index.subject_of.insert(code, subject);
        }
        index
    }

    /// The subject a printed code (`PHY.M204`) belongs to.
    pub(crate) fn subject(&self, code: &str) -> Option<&str> {
        self.subject_of.get(code).map(String::as_str)
    }

    /// Every code of the subject `code` belongs to, `code` included; just
    /// `code` when the registry does not list it.
    pub(crate) fn same_subject<'a>(&'a self, code: &'a str) -> Vec<&'a str> {
        match self
            .subject(code)
            .and_then(|subject| self.codes_of.get(subject))
        {
            Some(codes) => codes.iter().map(String::as_str).collect(),
            None => vec![code],
        }
    }
}

/// One year's stored catalog prepared for the finder: the rows it can list,
/// with syllabus links and search text, and the subject registry the study
/// guide's rows are matched through.
pub(crate) struct FinderCatalog {
    pub(super) courses: Vec<IndexedCourse>,
    pub(super) subjects: SubjectIndex,
    pub(super) language: ContentLanguage,
}
impl FinderCatalog {
    pub(crate) fn new(offerings: Vec<Value>, subjects: SubjectIndex, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let courses = offerings
            .into_iter()
            .filter_map(normalize_offering)
            .map(|course| {
                // The demo scene's offerings have no syllabus page.
                #[cfg(not(feature = "demo"))]
                let course = {
                    let mut course = course;
                    let url = crate::catalog::syllabus_url(text(&course, "id"), language.code());
                    course["syllabusUrl"] = url.into();
                    course
                };
                IndexedCourse::new(course, rooms)
            })
            .collect();
        Self {
            courses,
            subjects,
            language,
        }
    }
}

pub(crate) fn normalize_offering(mut row: Value) -> Option<Value> {
    if !row.is_object()
        || !row.get("id").is_some_and(Value::is_string)
        || !row.get("code").is_some_and(Value::is_string)
        || !row.get("quarters").is_some_and(Value::is_array)
        || !row.get("title").is_some_and(Value::is_object)
    {
        return None;
    }
    if !row.get("schedule").is_some_and(Value::is_array) {
        row["schedule"] = json!([]);
    }
    if !row.get("credits").is_some_and(Value::is_object) {
        row["credits"] = json!({"lecture":0,"exercise":0,"lab":0});
    }
    if !row.get("instructors").is_some_and(Value::is_array) {
        row["instructors"] = json!([]);
    }
    if !row.pointer("/format/kinds").is_some_and(Value::is_array) {
        row["format"] = json!({"kinds":[]});
    }
    if !row.get("instructionLanguage").is_some_and(Value::is_string) {
        row["instructionLanguage"] = json!("other");
    }
    Some(row)
}
