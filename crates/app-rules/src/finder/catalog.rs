//! One year's catalog prepared for searching.
use crate::finder::matching::IndexedCourse;
use crate::rooms::Rooms;
use crate::school::subjects::SubjectIndex;
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_url;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::Offering;
use std::sync::Arc;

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
