use super::IndexedCourse;
use app_rules::files::viewer::catalog;
use app_rules::rooms::Rooms;
use app_rules::school::departments::SyllabusDepartment;
use app_rules::school::subjects::SubjectIndex;
use app_rules::text::locale::{ContentLanguage, Localized};
use app_rules::workspace::records::text_or_empty as text;
#[cfg(not(feature = "demo"))]
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
impl FinderDepartment {
    /// `department` with its name in `language`.
    pub(super) fn shown(department: &SyllabusDepartment, language: ContentLanguage) -> Self {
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
