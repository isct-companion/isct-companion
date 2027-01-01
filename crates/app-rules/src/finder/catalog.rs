//! One year's catalog prepared for searching, and its departments as a search
//! names them.
use crate::finder::matching::IndexedCourse;
use crate::rooms::Rooms;
use crate::school::departments::SyllabusDepartment;
use crate::school::subjects::SubjectIndex;
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_url;
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::contracts::Offering;
use serde::{Deserialize, Serialize};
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

/// One year's stored catalog prepared for the finder: the rows it can list,
/// with syllabus links and search text, and the subject registry the study
/// guide's rows are matched through.
pub struct FinderCatalog {
    pub(crate) courses: Vec<Arc<IndexedCourse>>,
    pub(crate) subjects: SubjectIndex,
    pub(crate) language: ContentLanguage,
}
impl FinderCatalog {
    pub fn new(offerings: Vec<Offering>, subjects: SubjectIndex, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let courses = offerings
            .into_iter()
            .map(|offering| {
                // The demo scene's offerings have no syllabus page.
                #[cfg(not(feature = "demo"))]
                let offering = Offering {
                    syllabus_url: syllabus_url(&offering.meta.id, language.code()),
                    ..offering
                };
                Arc::new(IndexedCourse::new(offering, rooms))
            })
            .collect();
        Self { courses, subjects, language }
    }
}
