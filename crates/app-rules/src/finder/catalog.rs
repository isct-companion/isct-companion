//! One year's catalog prepared for searching, and its departments as a search
//! names them.
use crate::finder::matching::IndexedCourse;
use crate::reviews::{ReviewBrief, ReviewFile};
use crate::rooms::Rooms;
use crate::school::departments::SyllabusDepartment;
use crate::school::subjects::{printed_codes, SubjectIndex};
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_url;
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::records::array;
#[cfg(not(feature = "demo"))]
use crate::workspace::records::text_or_empty as text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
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
    pub fn shown(department: &SyllabusDepartment, language: ContentLanguage) -> Self {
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
pub struct FinderCatalog {
    pub(crate) courses: Vec<Arc<IndexedCourse>>,
    pub(crate) subjects: SubjectIndex,
    pub(crate) language: ContentLanguage,
}
impl FinderCatalog {
    pub fn new(offerings: Vec<Value>, subjects: SubjectIndex, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let courses = offerings
            .into_iter()
            .map(|course| {
                // The demo scene's offerings have no syllabus page.
                #[cfg(not(feature = "demo"))]
                let course = {
                    let mut course = course;
                    let url = syllabus_url(text(&course, "id"), language.code());
                    course["syllabusUrl"] = url.into();
                    course
                };
                Arc::new(IndexedCourse::new(course, rooms))
            })
            .collect();
        Self { courses, subjects, language }
    }

    /// What `file` says of the teachers of one class.
    pub(crate) fn reviews(&self, file: &ReviewFile, class: &IndexedCourse) -> Vec<ReviewBrief> {
        let code = crate::workspace::records::text_or_empty(&class.course, "code");
        let code = code.split('-').next().unwrap_or(code);
        let Some(subject) = printed_codes(code)
            .into_iter()
            .find_map(|code| self.subjects.subject(code))
        else {
            return Vec::new();
        };
        let teachers: Vec<String> = array(&class.course, "instructors")
            .iter()
            .filter_map(|name| Some(name.get("ja")?.as_str()?.to_owned()))
            .collect();
        file.briefs(subject, &teachers)
    }
}
