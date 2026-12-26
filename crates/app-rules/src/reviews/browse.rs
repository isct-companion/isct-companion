//! The subject list: this year's catalog and every reviewed subject, merged
//! by subject id and searched on the device, so no server learns what a
//! person looks for.
use super::{
    file::{Leaders, ReviewFile},
    model::*,
    tags,
};
use crate::school::subjects::{printed_codes, SubjectIndex};
use crate::text::locale::{ContentLanguage, Localized};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

/// Widths and compatibility forms aside, in lower case.
fn searchable(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

/// What the list reads of a class in the year's catalog.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogClass {
    code: String,
    title: Localized,
    instructors: Vec<Localized>,
    #[serde(default)]
    unit_code: Option<String>,
    quarters: Vec<String>,
}

#[derive(Default)]
struct Subject {
    title: String,
    search: String,
    codes: Vec<String>,
    teachers: Vec<String>,
    units: Vec<String>,
    quarters: Vec<u8>,
    offered: bool,
}

impl Subject {
    fn find_by(&mut self, name: &Localized) {
        for name in [&name.ja, &name.en].into_iter().flatten() {
            self.search.push(' ');
            self.search.push_str(name);
        }
    }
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
    /// This year's catalog.
    pub offerings: &'a [CatalogClass],
    pub index: &'a SubjectIndex,
    /// The subjects taken this quarter.
    pub current: &'a [String],
    pub language: ContentLanguage,
}

pub fn page(
    sources: Sources<'_>,
    filter: &BrowseFilter,
    sort: BrowseSort,
    offset: u32,
    limit: u32,
) -> BrowsePage {
    let Sources {
        file,
        offerings,
        index,
        current,
        language,
    } = sources;
    let mut subjects: BTreeMap<String, Subject> = BTreeMap::new();
    for offering in offerings {
        let code = offering.code.split('-').next().unwrap_or_default();
        let Some(id) = printed_codes(code)
            .into_iter()
            .find_map(|code| index.subject(code))
        else {
            continue;
        };
        let subject = subjects.entry(id.to_owned()).or_default();
        subject.offered = true;
        if subject.title.is_empty() {
            let title = offering.title.pick(language);
            subject.title = title.unwrap_or_default().to_owned();
        }
        subject.find_by(&offering.title);
        for name in &offering.instructors {
            subject.find_by(name);
            let Some(name) = name.pick(language).filter(|name| *name != "各教員") else {
                continue;
            };
            if !subject.teachers.iter().any(|known| known == name) {
                subject.teachers.push(name.to_owned());
            }
        }
        subject.units.extend(offering.unit_code.clone());
        for quarter in &offering.quarters {
            let number = quarter.trim_end_matches('Q');
            subject.quarters.extend(number.parse::<u8>().ok());
        }
    }
    if let Some(file) = file {
        for (id, names) in &file.names {
            let subject = subjects.entry(id.clone()).or_default();
            if subject.title.is_empty() {
                subject.title = file
                    .title(id, language == ContentLanguage::En)
                    .unwrap_or_default();
            }
            subject.find_by(&Localized {
                ja: Some(names.ja.clone()),
                en: names.en.clone(),
            });
        }
    }
    let words: Vec<String> = searchable(&filter.query)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut rows: Vec<BrowseRow> = Vec::new();
    for (id, mut subject) in subjects {
        subject.codes = index.codes(&id).to_vec();
        subject.quarters.sort_unstable();
        subject.quarters.dedup();
        let haystack = searchable(&format!("{} {}", subject.search, subject.codes.join(" ")));
        if !words.iter().all(|word| haystack.contains(word.as_str()))
            || filter
                .department
                .as_ref()
                .is_some_and(|unit| !subject.units.contains(unit))
            || (filter.offered_this_year && !subject.offered)
            || filter
                .quarter
                .is_some_and(|quarter| !subject.quarters.contains(&quarter))
        {
            continue;
        }
        let (people, leaders) = file.map(|file| file.leaders(&id)).unwrap_or_default();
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
            current: current.contains(&id),
            title: subject.title,
            codes: subject.codes,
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
            subject: id,
        });
    }
    let first_current = words.is_empty();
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
        reviewed_only: !filter.tags.is_empty(),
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
