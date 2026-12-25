//! One year's catalog prepared for searching, and its departments as a search
//! names them.
use crate::finder::matching::IndexedCourse;
use crate::finder::personal::weekly;
use crate::finder::source::CatalogYears;
use crate::rooms::Rooms;
use crate::schedule::plan_rows::first_quarter;
use crate::school::departments::SyllabusDepartment;
use crate::school::subjects::SubjectIndex;
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_url;
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::records::text_or_empty as text;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

/// The stored catalog one year is planned from, prepared for the finder: the rows it can list,
/// with syllabus links and search text, and the subject registry the study
/// guide's rows are matched through.
pub struct FinderCatalog {
    pub(crate) years: CatalogYears,
    pub(crate) courses: Vec<IndexedCourse>,
    pub(crate) subjects: SubjectIndex,
    pub(crate) language: ContentLanguage,
    /// Each row's place in `courses` by offering id.
    by_id: HashMap<String, usize>,
    /// The places of the classes of each subject, in catalog order.
    by_subject: HashMap<String, Vec<usize>>,
    /// Per quarter: whether its year's own syllabus lists class times there
    /// (`publishes`).
    timed: [bool; 4],
}
impl FinderCatalog {
    pub fn new(
        years: CatalogYears,
        offerings: Vec<Value>,
        subjects: SubjectIndex,
        rooms: &Rooms,
    ) -> Self {
        let language = rooms.language();
        let mut by_subject = HashMap::<String, Vec<usize>>::new();
        let courses = offerings
            .into_iter()
            .enumerate()
            .map(|(index, course)| {
                // The demo scene's offerings have no syllabus page.
                #[cfg(not(feature = "demo"))]
                let course = {
                    let mut course = course;
                    let url = syllabus_url(text(&course, "id"), language.code());
                    course["syllabusUrl"] = url.into();
                    course
                };
                let owned = |subjects: Vec<&str>| -> Vec<String> {
                    subjects.into_iter().map(str::to_owned).collect()
                };
                let code = text(&course, "code");
                let named = owned(subjects.subjects_of(code));
                let one_class_of = owned(subjects.one_class_of(code, &course["credits"]));
                for subject in &named {
                    by_subject.entry(subject.clone()).or_default().push(index);
                }
                IndexedCourse::new(course, (named, one_class_of), rooms)
            })
            .collect::<Vec<_>>();
        let by_id = courses
            .iter()
            .enumerate()
            .map(|(index, class)| (text(&class.course, "id").to_owned(), index))
            .collect();
        let mut timed = [false; 4];
        for class in &courses {
            let course = &class.course;
            if let Some(index) = first_quarter(course).map(|quarter| usize::from(quarter - 1)) {
                timed[index] |= course["year"].as_i64() == Some(i64::from(years[index]))
                    && weekly(course).next().is_some();
            }
        }
        Self {
            years,
            courses,
            subjects,
            language,
            by_id,
            by_subject,
            timed,
        }
    }

    /// The subjects a printed code names, whatever class it is of; a code
    /// the registry does not list stands for itself.
    pub(crate) fn subjects_of<'a>(&'a self, code: &'a str) -> Vec<&'a str> {
        self.subjects.subjects_of(code)
    }

    /// Whether two printed codes name a subject in common: two classes of
    /// one course, or a course and its other code.
    pub(crate) fn same_subject(&self, code: &str, other: &str) -> bool {
        let subjects = self.subjects_of(code);
        self.subjects_of(other)
            .iter()
            .any(|subject| subjects.contains(subject))
    }

    /// Every class of the subject `code` names, in catalog order.
    pub(crate) fn classes(&self, code: &str) -> Vec<&IndexedCourse> {
        let mut places: Vec<_> = self
            .subjects_of(code)
            .into_iter()
            .filter_map(|subject| self.by_subject.get(subject))
            .flatten()
            .copied()
            .collect();
        places.sort_unstable();
        places.dedup();
        places
            .into_iter()
            .map(|place| &self.courses[place])
            .collect()
    }

    /// The offering with this id.
    pub(crate) fn offering(&self, id: &str) -> Option<&IndexedCourse> {
        self.by_id.get(id).map(|index| &self.courses[*index])
    }

    /// Whether `year`'s own syllabus of a quarter (1 to 4) is out: the
    /// quarter is planned from it, and it lists class times there. A quarter
    /// no year has published yet is `year`'s by default (`catalog_years`),
    /// with nothing to check a plan against.
    pub(crate) fn publishes(&self, year: i32, quarter: u8) -> bool {
        let index = usize::from(quarter).saturating_sub(1);
        self.years
            .get(index)
            .is_some_and(|own| i32::from(*own) == year)
            && self.timed.get(index) == Some(&true)
    }
}
