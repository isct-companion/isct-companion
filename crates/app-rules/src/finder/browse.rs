//! The subject list of course reviews: this year's catalog and every reviewed subject, merged
//! by subject id and searched on the device, so no server learns what a
//! person looks for.
use crate::finder::FinderCatalog;
use crate::reviews::{
    tags, BrowseFilter, BrowsePage, BrowseRow, BrowseSort, BrowseTag, Leaders, ReviewFile,
};
use crate::text::locale::ContentLanguage;
use crate::text::search::{has_words, searchable};
use crate::workspace::records::{array, text_or_empty as text};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Subject<'a> {
    title: String,
    /// Its classes' search text.
    classes: Vec<&'a str>,
    teachers: Vec<String>,
    units: Vec<&'a str>,
    quarters: Vec<u8>,
}

/// The answers that pass each tag filter, with their question.
fn wanted(tag: BrowseTag) -> (&'static str, &'static str) {
    match tag {
        BrowseTag::NoExam => ("exam", "grade.no-exam"),
        BrowseTag::NoAttendance => ("attendance", "class.att-none"),
        BrowseTag::LightWork => ("workload", "work.light"),
        BrowseTag::OpenBook => ("materials", "exam.open"),
        BrowseTag::LikePastPapers => ("pastPapers", "exam.past-like"),
    }
}

/// What the list is built from on the device.
pub struct Sources<'a> {
    pub file: Option<&'a ReviewFile>,
    /// This year's.
    pub catalog: &'a FinderCatalog,
    /// The subjects taken this quarter.
    pub current: &'a [String],
}

pub fn page(
    sources: Sources<'_>,
    filter: &BrowseFilter,
    sort: BrowseSort,
    offset: u32,
    limit: u32,
) -> BrowsePage {
    let Sources { file, catalog, current } = sources;
    let english = catalog.language == ContentLanguage::En;
    let mut subjects: BTreeMap<&str, Subject<'_>> = BTreeMap::new();
    for class in &catalog.courses {
        let Some(id) = &class.subject else { continue };
        let subject = subjects.entry(id).or_default();
        subject.classes.push(&class.haystack);
        if subject.title.is_empty() {
            subject.title = text(&class.course, "title").to_owned();
        }
        let teachers = array(&class.course, "instructors").iter();
        for name in teachers.filter_map(Value::as_str) {
            if name != "各教員" && !subject.teachers.iter().any(|known| known == name) {
                subject.teachers.push(name.to_owned());
            }
        }
        subject.units.push(text(&class.course, "unitCode"));
        let quarters = array(&class.course, "quarters").iter();
        for quarter in quarters.filter_map(Value::as_str) {
            let number = quarter.trim_end_matches('Q');
            subject.quarters.extend(number.parse::<u8>().ok());
        }
    }
    for id in file.iter().flat_map(|file| file.names.keys()) {
        subjects.entry(id).or_default();
    }
    let typed = searchable(&filter.query);
    let mut rows: Vec<BrowseRow> = Vec::new();
    for (id, mut subject) in subjects {
        let codes = catalog.subjects.codes(id);
        let names = file.and_then(|file| file.names.get(id));
        if subject.title.is_empty() {
            let title = file.and_then(|file| file.title(id, english));
            subject.title = title.unwrap_or_default();
        }
        subject.quarters.sort_unstable();
        subject.quarters.dedup();
        let known: Vec<&str> = names
            .iter()
            .flat_map(|names| [Some(names.ja.as_str()), names.en.as_deref()])
            .flatten()
            .chain(codes.iter().map(String::as_str))
            .collect();
        let known = searchable(&known.join(" "));
        let mut texts = subject.classes.clone();
        texts.push(&known);
        if !has_words(&texts, &typed)
            || filter
                .department
                .as_deref()
                .is_some_and(|unit| !subject.units.contains(&unit))
            || (filter.offered_this_year && subject.classes.is_empty())
            || filter
                .quarter
                .is_some_and(|quarter| !subject.quarters.contains(&quarter))
        {
            continue;
        }
        let (people, leaders) = file.map(|file| file.leaders(id)).unwrap_or_default();
        if (filter.reviewed || !filter.tags.is_empty()) && people == 0 {
            continue;
        }
        let matched: Vec<String> = leaders
            .iter()
            .filter(|teacher| {
                filter.tags.iter().all(|tag| {
                    let (row, answer) = wanted(*tag);
                    teacher
                        .answers
                        .get(row)
                        .is_some_and(|given| given == answer)
                })
            })
            .map(|teacher| teacher.teachers.clone())
            .collect();
        if !filter.tags.is_empty() && matched.is_empty() {
            continue;
        }
        rows.push(BrowseRow {
            current: current.iter().any(|current| current == id),
            title: subject.title,
            codes: codes.to_vec(),
            teachers: subject.teachers,
            people,
            tags: agreed(&leaders),
            matched_teachers: if filter.tags.is_empty() {
                Vec::new()
            } else {
                matched
                    .into_iter()
                    .filter(|name| !name.is_empty())
                    .collect()
            },
            quarters: subject.quarters,
            subject: id.to_owned(),
        });
    }
    let first_current = typed.trim().is_empty();
    rows.sort_by(|left, right| {
        let current = if first_current {
            right.current.cmp(&left.current)
        } else {
            std::cmp::Ordering::Equal
        };
        current
            .then_with(|| match sort {
                BrowseSort::Reviews => right.people.cmp(&left.people),
                BrowseSort::Code => left.codes.first().cmp(&right.codes.first()),
            })
            .then_with(|| left.codes.first().cmp(&right.codes.first()))
    });
    let total = rows.len() as u32;
    BrowsePage {
        rows: rows
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect(),
        total,
        needs_identity: false,
    }
}

/// Up to three facts on which no two teachers' reviews differ: a list row
/// names no teacher beside them.
fn agreed(leaders: &[Leaders]) -> Vec<String> {
    let mut given: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    for teacher in leaders {
        for (row, tag) in &teacher.answers {
            given.entry(tags::row_order(row)).or_default().insert(tag);
        }
    }
    let same = given
        .into_values()
        .filter_map(|tags| (tags.len() == 1).then(|| tags.into_iter().next()).flatten());
    same.filter(|tag| tags::is_fact(tag))
        .map(str::to_owned)
        .take(3)
        .collect()
}
