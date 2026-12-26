//! One year's catalog prepared for searching, and its departments as a search
//! names them.
use crate::finder::matching::{undotted, IndexedCourse};
use crate::rooms::Rooms;
use crate::school::departments::SyllabusDepartment;
use crate::school::subjects::SubjectIndex;
#[cfg(not(feature = "demo"))]
use crate::school::syllabus::syllabus_url;
use crate::text::locale::{ContentLanguage, Localized};
use crate::text::search::searchable;
use crate::text::spelling::{respelled, Words};
use crate::workspace::records::{array, text_or_empty as text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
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

/// One subject of the year, as course reviews list it.
#[derive(Default)]
pub(crate) struct CatalogSubject {
    /// The words all its classes' titles start with: `English 2` of
    /// `English 2 1` and `English 2 10`.
    pub(crate) title: String,
    pub(crate) teachers: Vec<String>,
    /// The unit and quarters of its classes, each pair once.
    pub(crate) given: Vec<(String, Vec<u8>)>,
    /// Its classes in `FinderCatalog::courses`.
    pub(crate) classes: Vec<usize>,
    /// The search text of its codes, earlier years' included.
    pub(crate) codes: String,
    /// Its codes and titles, by which matches are ranked (`rank`).
    pub(crate) names: Vec<String>,
}
impl CatalogSubject {
    fn add(&mut self, at: usize, course: &Value) {
        self.classes.push(at);
        let title = text(course, "title");
        if self.title.is_empty() {
            self.title = title.to_owned();
        } else if let Some(shared) = shared_words(&self.title, title) {
            self.title = shared;
        }
        for name in array(course, "instructors")
            .iter()
            .filter_map(Value::as_str)
        {
            if name != "各教員" && !self.teachers.iter().any(|known| known == name) {
                self.teachers.push(name.to_owned());
            }
        }
        let quarters = array(course, "quarters").iter();
        let given = (
            text(course, "unitCode").to_owned(),
            quarters
                .filter_map(|quarter| quarter.as_str()?.trim_end_matches('Q').parse().ok())
                .collect(),
        );
        if !self.given.contains(&given) {
            self.given.push(given);
        }
    }

    pub(crate) fn quarters(&self) -> Vec<u8> {
        let mut quarters: Vec<u8> = self
            .given
            .iter()
            .flat_map(|(_, given)| given)
            .copied()
            .collect();
        quarters.sort_unstable();
        quarters.dedup();
        quarters
    }
}

/// The words `one` and `other` both start with, unless there are none.
fn shared_words(one: &str, other: &str) -> Option<String> {
    let words = one.split_whitespace().zip(other.split_whitespace());
    let shared: Vec<&str> = words
        .take_while(|(one, other)| one == other)
        .map(|(word, _)| word)
        .collect();
    (!shared.is_empty()).then(|| shared.join(" "))
}

/// The search text of a subject's codes, each also without its dot.
pub(crate) fn code_text(codes: &[String]) -> String {
    let written: Vec<String> = codes
        .iter()
        .flat_map(|code| [code.clone(), undotted(code)])
        .collect();
    searchable(&written.join(" "))
}

/// One year's stored catalog prepared for searching, by class in the finder
/// and by subject in course reviews: its rows with syllabus links and search
/// text, and the subject registry they are matched through.
pub struct FinderCatalog {
    pub(crate) courses: Vec<Arc<IndexedCourse>>,
    /// The subjects its classes belong to.
    pub(crate) listed: BTreeMap<String, CatalogSubject>,
    words: Words,
    pub subjects: SubjectIndex,
    pub(crate) language: ContentLanguage,
}
impl FinderCatalog {
    /// What the year's catalog calls a subject.
    pub fn subject_title(&self, subject: &str) -> Option<&str> {
        self.listed
            .get(subject)
            .map(|subject| subject.title.as_str())
            .filter(|title| !title.is_empty())
    }

    pub fn new(offerings: Vec<Value>, subjects: SubjectIndex, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let courses: Vec<_> = offerings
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
                Arc::new(IndexedCourse::new(course, &subjects, rooms))
            })
            .collect();
        let mut listed: BTreeMap<String, CatalogSubject> = BTreeMap::new();
        for (at, class) in courses.iter().enumerate() {
            if let Some(subject) = &class.subject {
                listed
                    .entry(subject.clone())
                    .or_default()
                    .add(at, &class.course);
            }
        }
        for (id, subject) in &mut listed {
            subject.codes = code_text(subjects.codes(id));
            let codes = subject.codes.split_whitespace().map(str::to_owned);
            let titles = subject.classes.iter().flat_map(|at| &courses[*at].names);
            let names: BTreeSet<String> = codes.chain(titles.cloned()).collect();
            subject.names = names.into_iter().collect();
        }
        let words = Words::new(courses.iter().map(|class| class.haystack.as_str()));
        Self {
            courses,
            listed,
            words,
            subjects,
            language,
        }
    }

    /// `typed` (`searchable`) as the catalog and `more` spell it, where they
    /// contain a word of it nowhere.
    pub(crate) fn respelled(&self, typed: &str, more: &[&str]) -> Option<String> {
        let classes = || self.courses.iter().map(|class| class.haystack.as_str());
        respelled(typed, &self.words, |word| {
            classes()
                .chain(more.iter().copied())
                .any(|text| text.contains(word))
        })
    }
}
