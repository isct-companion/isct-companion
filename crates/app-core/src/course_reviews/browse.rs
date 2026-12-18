//! The subject list: this year's catalog and every reviewed subject, merged
//! by subject id and searched on the device, so no server learns what a
//! person looks for.
use super::{file::ReviewFile, model::*};
use crate::course_query::{conditions::normalized, SubjectIndex};
use crate::locale::{pick, ContentLanguage};
use crate::schedule::text;
use serde_json::Value;
use std::collections::BTreeMap;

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

/// The answer each tag filter needs on its question.
fn wanted(tag: BrowseTag) -> (&'static str, &'static str) {
    match tag {
        BrowseTag::NoExam => ("exam", "grade.no_exam"),
        BrowseTag::NoAttendance => ("attendance", "class.att_none"),
        BrowseTag::LightWork => ("workload", "work.light"),
        BrowseTag::OpenBook => ("materials", "exam.open"),
        BrowseTag::LikePastPapers => ("pastPapers", "exam.past_like"),
    }
}

/// What the list is built from on the device.
pub(super) struct Sources<'a> {
    pub(super) file: Option<&'a ReviewFile>,
    /// This year's catalog.
    pub(super) offerings: &'a [Value],
    pub(super) index: &'a SubjectIndex,
    /// The subjects taken this quarter.
    pub(super) current: &'a [String],
    pub(super) language: ContentLanguage,
}

pub(super) fn page(
    sources: Sources<'_>,
    filter: &BrowseFilter,
    sort: BrowseSort,
    offset: u32,
    limit: u32,
) -> BrowsePage {
    let Sources { file, offerings, index, current, language } = sources;
    let mut subjects: BTreeMap<String, Subject> = BTreeMap::new();
    for offering in offerings {
        let Some(code) = text(offering, "code") else { continue };
        let code = code.split('-').next().unwrap_or(code);
        let Some(id) = index.subject(code) else { continue };
        let subject = subjects.entry(id.to_owned()).or_default();
        subject.offered = true;
        if subject.title.is_empty() {
            subject.title = pick(offering.get("title"), language).unwrap_or_default().to_owned();
        }
        for language in ["ja", "en"] {
            subject.search.push(' ');
            subject.search.push_str(offering.pointer(&format!("/title/{language}")).and_then(Value::as_str).unwrap_or(""));
        }
        for name in offering["instructors"].as_array().into_iter().flatten() {
            if let Some(name) = pick(Some(name), language).filter(|name| *name != "各教員") {
                if !subject.teachers.iter().any(|known| known == name) {
                    subject.teachers.push(name.to_owned());
                }
            }
            for language in ["ja", "en"] {
                subject.search.push(' ');
                subject.search.push_str(name[language].as_str().unwrap_or(""));
            }
        }
        if let Some(unit) = text(offering, "unitCode") {
            subject.units.push(unit.to_owned());
        }
        for quarter in offering["quarters"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(number) = quarter.strip_suffix('Q').and_then(|number| number.parse().ok()) {
                subject.quarters.push(number);
            }
        }
    }
    if let Some(file) = file {
        for (id, names) in &file.names {
            let subject = subjects.entry(id.clone()).or_default();
            if subject.title.is_empty() {
                subject.title = file.title(id, language == ContentLanguage::En).unwrap_or_default();
            }
            subject.search.push(' ');
            subject.search.push_str(&names.ja);
            subject.search.push(' ');
            subject.search.push_str(names.en.as_deref().unwrap_or(""));
        }
    }
    let words: Vec<String> = normalized(&filter.query)
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut rows: Vec<BrowseRow> = Vec::new();
    for (id, mut subject) in subjects {
        subject.codes = index.codes(&id).to_vec();
        subject.quarters.sort_unstable();
        subject.quarters.dedup();
        let haystack = normalized(&format!("{} {} {}", subject.search, subject.codes.join(" "), subject.teachers.join(" "))).to_lowercase();
        if !words.iter().all(|word| haystack.contains(word.as_str()))
            || filter.department.as_ref().is_some_and(|unit| !subject.units.contains(unit))
            || (filter.offered_this_year && !subject.offered)
            || filter.quarter.is_some_and(|quarter| !subject.quarters.contains(&quarter))
        {
            continue;
        }
        let (people, leaders) = file.map(|file| file.summary(&id)).unwrap_or_default();
        if (filter.reviewed || !filter.tags.is_empty()) && people == 0 {
            continue;
        }
        if !filter.tags.iter().all(|tag| {
            let (row, answer) = wanted(*tag);
            leaders.get(row).is_some_and(|leader| leader == answer)
        }) {
            continue;
        }
        rows.push(BrowseRow {
            current: current.contains(&id),
            title: subject.title,
            codes: subject.codes,
            teachers: subject.teachers,
            people,
            tags: leaders
                .into_values()
                .filter(|tag| super::tags::tag(tag).is_some_and(|tag| tag.kind == "fact"))
                .take(3)
                .collect(),
            quarters: subject.quarters,
            subject: id,
        });
    }
    let first_current = words.is_empty();
    rows.sort_by(|left, right| {
        let current = if first_current { right.current.cmp(&left.current) } else { std::cmp::Ordering::Equal };
        current.then_with(|| match sort {
            BrowseSort::Reviews => right.people.cmp(&left.people),
            BrowseSort::Code => left.codes.first().cmp(&right.codes.first()),
        })
        .then_with(|| left.codes.first().cmp(&right.codes.first()))
    });
    let total = rows.len() as u32;
    BrowsePage {
        rows: rows.into_iter().skip(offset as usize).take(limit as usize).collect(),
        total,
        reviewed_only: !filter.tags.is_empty(),
    }
}
