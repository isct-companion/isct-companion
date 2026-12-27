//! One offering's syllabus as its page shows it, from Isct-Data's structured
//! copy (`syllabus/{year}/courses`, docs/syllabus.md there). What that copy
//! could not read, or leaves on the school's page, is named here, never
//! guessed; the school's page stays one link away.
use crate::error::RuleError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The one format of the syllabus files this app reads.
const FORMAT: u64 = 1;

/// A part of the school's page.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum SyllabusPart {
    Summary,
    Grading,
    Textbooks,
    References,
    Practice,
    OfficeHours,
    Other,
}

impl SyllabusPart {
    /// The part a published name is about (`grading.percent`); `None` for a
    /// part a later file adds.
    fn of(name: &str) -> Option<Self> {
        Some(match name.split('.').next()? {
            "summary" => Self::Summary,
            "grading" => Self::Grading,
            "textbooks" => Self::Textbooks,
            "references" => Self::References,
            "practice" => Self::Practice,
            "officeHours" => Self::OfficeHours,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

/// What there is to show of an offering's syllabus.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CourseSyllabus {
    Structured {
        syllabus: Box<SyllabusView>,
    },
    /// The school's page holds no syllabus text yet.
    Unwritten,
    /// Isct-Data has no structured copy; the school's page may have the text.
    SchoolPage,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyllabusView {
    pub summary: Option<String>,
    pub keywords: Vec<String>,
    pub grading: Vec<SyllabusGradingItem>,
    /// The course is only passed or failed.
    pub pass_fail: bool,
    /// The Japanese and the English page give different shares.
    pub grading_differs: bool,
    /// What the school asks for before or while taking it, in its words.
    pub prerequisites: Option<String>,
    pub lessons: Vec<SyllabusLesson>,
    pub textbooks: Vec<SyllabusBook>,
    pub references: Vec<SyllabusBook>,
    pub related: Vec<SyllabusCourse>,
    /// Parts with something the copy could not read: unknown, not absent.
    pub unread: Vec<SyllabusPart>,
    /// Parts the school's page says more about.
    pub more: Vec<SyllabusPart>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyllabusGradingItem {
    pub label: String,
    /// Its share. The shares given add up to 100; a page may name items
    /// without one beside them.
    pub percent: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyllabusLesson {
    pub topic: Option<String>,
    /// What to do for it.
    pub work: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyllabusBook {
    pub title: String,
    /// Who wrote it, the edition, the publisher and the year, as far as given.
    pub detail: String,
    pub isbn: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct SyllabusCourse {
    pub code: String,
    pub title: Option<String>,
}

/// A page of the published file. Keys it does not know are ignored.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Page {
    summary: Option<String>,
    keywords: Vec<String>,
    grading: Grading,
    textbooks: Vec<Book>,
    references: Vec<Book>,
    lessons: Vec<SyllabusLesson>,
    related: Vec<SyllabusCourse>,
    prerequisites: Option<String>,
    more: Vec<String>,
    refused: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Grading {
    items: Vec<SyllabusGradingItem>,
    pass_fail: bool,
}

#[derive(Deserialize)]
struct Book {
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    edition: Option<String>,
    publisher: Option<String>,
    year: Option<i32>,
    #[serde(default)]
    isbn: Vec<String>,
}

impl From<Book> for SyllabusBook {
    fn from(book: Book) -> Self {
        let detail = [
            (!book.authors.is_empty()).then(|| book.authors.join(", ")),
            book.edition,
            book.publisher,
            book.year.map(|year| year.to_string()),
        ];
        Self {
            title: book.title,
            detail: detail.into_iter().flatten().collect::<Vec<_>>().join(" · "),
            isbn: book.isbn,
        }
    }
}

fn parts(names: &[String]) -> Vec<SyllabusPart> {
    let mut parts = Vec::new();
    for part in names.iter().filter_map(|name| SyllabusPart::of(name)) {
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    parts
}

/// The syllabus of `offering` in one published file, from the school's page
/// in `language`; `None` when the file does not hold it.
pub fn syllabus(
    file: &Value,
    offering: &str,
    language: &str,
) -> Result<Option<SyllabusView>, RuleError> {
    if file["schemaVersion"].as_u64() != Some(FORMAT) {
        return Err(RuleError::Compatibility(
            "unsupported syllabus file format".into(),
        ));
    }
    let Some(course) = file["courses"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|course| course["id"].as_str() == Some(offering))
    else {
        return Ok(None);
    };
    let mut page = Page::deserialize(&course[language])?;
    // The school's page holds rows left blank after the last lesson, and
    // courses listed twice.
    page.lessons
        .retain(|lesson| lesson.topic.is_some() || lesson.work.is_some());
    let mut related: Vec<SyllabusCourse> = Vec::new();
    for course in page.related {
        if !related.contains(&course) {
            related.push(course);
        }
    }
    let books = |books: Vec<Book>| books.into_iter().map(SyllabusBook::from).collect();
    Ok(Some(SyllabusView {
        summary: page.summary,
        keywords: page.keywords,
        grading: page.grading.items,
        pass_fail: page.grading.pass_fail,
        grading_differs: course["gradingDiffers"].as_bool().unwrap_or(false),
        prerequisites: page.prerequisites,
        lessons: page.lessons,
        textbooks: books(page.textbooks),
        references: books(page.references),
        related,
        unread: parts(&page.refused),
        more: parts(&page.more),
    }))
}
