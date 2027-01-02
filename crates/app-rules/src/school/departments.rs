//! The departments of the syllabus, which ship inside the binary.
use crate::text::locale::{ContentLanguage, Localized};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// One department as the syllabus lists it (`departments.json`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyllabusDepartment {
    pub id: String,
    pub name: Localized,
    pub unit_code: String,
    #[serde(default)]
    pub code_prefix: String,
    #[serde(default)]
    pub scope: Option<String>,
}

impl SyllabusDepartment {
    /// Every department in `departments.json`, parsed once. The file ships
    /// inside the binary, so a table that does not parse is a build defect
    /// `isct_data_the_listed_departments_are_the_study_guides` catches; it
    /// reads as empty here.
    pub fn all() -> &'static [Self] {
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
}

/// A department as the app shows it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct DepartmentView {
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

impl DepartmentView {
    /// Every department of the syllabus, named in `language`.
    pub fn all(language: ContentLanguage) -> Vec<Self> {
        let departments = SyllabusDepartment::all().iter();
        departments
            .map(|department| Self::shown(department, language))
            .collect()
    }

    /// `department` with its name in `language`.
    fn shown(department: &SyllabusDepartment, language: ContentLanguage) -> Self {
        let name = department
            .name
            .pick(language)
            .map_or_else(|| department.id.clone(), str::to_owned);
        Self {
            id: department.id.clone(),
            name,
            unit_code: department.unit_code.clone(),
            code_prefix: department.code_prefix.clone(),
            scope: department.scope.clone(),
            names: department.name.clone(),
        }
    }

    /// The names a typed word may be, its id among them.
    pub(crate) fn typed_names(&self) -> impl Iterator<Item = &String> {
        [
            Some(&self.id),
            self.names.ja.as_ref(),
            self.names.en.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// The finder key for the department `id`: the id itself, the same in
/// every language, so a key never shows one language's name in another
/// (`conditions::word`).
pub(crate) fn department_key(id: &str) -> Option<String> {
    SyllabusDepartment::by_id(id).map(|department| department.id.clone())
}
