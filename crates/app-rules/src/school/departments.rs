//! The departments of the syllabus, which ship inside the binary.
use crate::text::locale::Localized;
use serde::Deserialize;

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

/// The finder key for the department `id`: the id itself, the same in
/// every language, so a key never shows one language's name in another
/// (`conditions::word`).
pub(crate) fn department_key(id: &str) -> Option<String> {
    SyllabusDepartment::by_id(id).map(|department| department.id.clone())
}
