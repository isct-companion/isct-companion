//! What a set of reviews comes to: its people, answers, grades and comments,
//! by year.
use super::{
    layout::{groups, opposed, share, ATTENDANCE, NO_EXAM},
    model::*,
    tags,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Years up to this one are shown apart: many exams were online.
const EARLY_UNTIL: u16 = 2021;
/// The bands the service counts marks in.
const BANDS: [&str; 5] = ["fail", "60", "70", "80", "90"];
/// Fewer people than this may not speak for the class.
const FEW: u32 = 5;
const EXAMS: [&str; 2] = ["basis.final-exam", "basis.midterm-exam"];

#[derive(Clone, Deserialize)]
pub(super) struct PastLength {
    pub(super) report: ReportKind,
    pub(super) unit: LengthUnit,
    pub(super) low: Option<u32>,
    pub(super) high: Option<u32>,
    pub(super) count: u32,
}

/// One review, one past class or one subject's marks, as the pages count it.
pub(super) struct Entry<'a> {
    pub(super) year: Option<u16>,
    pub(super) teachers: Vec<&'a str>,
    pub(super) people: u32,
    /// Whether `people` answered for their whole class too, and count there.
    pub(super) singled_out: bool,
    pub(super) tags: Vec<(&'a str, u32)>,
    pub(super) lengths: Vec<PastLength>,
    pub(super) grades: Option<[u32; 5]>,
    pub(super) passed: u32,
    /// The id of a review with a text.
    pub(super) text: Option<&'a str>,
    /// Who said that there is no exam, without naming a tag for it.
    pub(super) no_exam: u32,
}

impl Entry<'_> {
    pub(super) fn early(&self) -> bool {
        self.year.is_some_and(|year| year <= EARLY_UNTIL)
    }

    /// The marks of a subject, which say no year and nothing else.
    fn only_marks(&self) -> bool {
        self.year.is_none() && self.people == 0
    }

    pub(super) fn recent(&self) -> bool {
        !self.early() && !self.only_marks()
    }

    pub(super) fn years(&self, count: u32) -> YearCount {
        YearCount { year: self.year, count }
    }
}

/// `counts` with one entry for each year, newest first.
pub(super) fn by_year(counts: impl IntoIterator<Item = YearCount>) -> Vec<YearCount> {
    let mut years: BTreeMap<_, u32> = BTreeMap::new();
    for YearCount { year, count } in counts {
        *years.entry(std::cmp::Reverse(year)).or_default() += count;
    }
    years
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(std::cmp::Reverse(year), count)| YearCount { year, count })
        .collect()
}

/// How many answered in `tags` what the grade rests on, where nothing in them
/// speaks of an exam.
pub(super) fn without_exam(tags: &[(&str, u32)]) -> u32 {
    if tags.iter().any(|(tag, _)| speaks_of_exam(tag)) {
        return 0;
    }
    let basis = tags.iter().filter(|(tag, _)| in_row(tag, &["basis"]));
    basis.map(|(_, count)| *count).max().unwrap_or(0)
}

/// Whether `tag` says that there is an exam, or that there is none.
pub(super) fn speaks_of_exam(tag: &str) -> bool {
    tag == NO_EXAM
        || EXAMS.contains(&tag)
        || in_row(tag, &["exam", "examForm", "materials", "bring", "pastPapers"])
}

fn in_row(tag: &str, rows: &[&str]) -> bool {
    tags::tag(tag).is_some_and(|tag| rows.contains(&tag.row.as_str()))
}

/// What teachers are compared by: the first of their `periods`.
pub(super) fn compared(periods: &[ReviewPeriod]) -> ComparedTeacher {
    let first = periods.first();
    let recommend = first.and_then(|first| first.opposed.iter().find(|row| row.row == "recommend"));
    ComparedTeacher {
        people: first.map_or(0, |first| first.people),
        early: first.is_some_and(|first| first.early),
        recommend: recommend.cloned(),
        bands: first
            .and_then(|first| first.grades.as_ref())
            .map(|grades| grades.bands.clone())
            .unwrap_or_default(),
    }
}

/// The later years together, unless all is of one year, then each of them,
/// then 2021 and before. Marks say no year: they count with the later years,
/// and stand last where no one said anything of those.
pub(super) fn periods(entries: &[Entry<'_>]) -> Vec<ReviewPeriod> {
    let (early, recent): (Vec<_>, Vec<_>) = entries.iter().partition(|entry| entry.early());
    let years: BTreeSet<Option<u16>> = recent.iter().map(|entry| entry.year).collect();
    let marks = recent.iter().all(|entry| entry.only_marks());
    let mut periods = Vec::new();
    if !marks && (years.len() > 1 || years.contains(&None)) {
        periods.push(period(&recent, None, false));
    }
    for year in years.into_iter().rev().flatten() {
        let entries: Vec<_> = recent
            .iter()
            .copied()
            .filter(|entry| entry.year == Some(year))
            .collect();
        periods.push(period(&entries, Some(year), false));
    }
    if !early.is_empty() {
        periods.push(period(&early, None, true));
    }
    if marks && !recent.is_empty() {
        periods.push(period(&recent, None, false));
    }
    periods
}

fn period(entries: &[&Entry<'_>], year: Option<u16>, early: bool) -> ReviewPeriod {
    let people = entries.iter().map(|entry| entry.people).sum::<u32>();
    let mut counts = [0; 5];
    let mut passed = 0;
    for entry in entries {
        passed += entry.passed;
        for (sum, count) in counts.iter_mut().zip(entry.grades.unwrap_or_default()) {
            *sum += count;
        }
    }
    let marked = counts.iter().sum::<u32>();
    let graded = marked + passed;
    let mut texts: Vec<PeriodText> = entries
        .iter()
        .filter_map(|entry| {
            Some(PeriodText {
                id: entry.text?.to_owned(),
                year: entry.year,
            })
        })
        .collect();
    texts.sort_by_key(|text| std::cmp::Reverse(text.year));
    let rows = rows(entries);
    ReviewPeriod {
        year,
        early,
        people,
        few: people < FEW,
        opposed: opposed(&rows, people),
        groups: groups(rows),
        grades: (graded > 0).then(|| GradeBands {
            bands: BANDS
                .iter()
                .zip(counts)
                .filter(|_| marked > 0)
                .map(|(band, count)| GradeBand {
                    band: (*band).to_owned(),
                    count,
                    share: share(count, marked),
                })
                .collect(),
            passed,
            few: graded < FEW,
        }),
        texts,
    }
}

pub(super) fn rows(entries: &[&Entry<'_>]) -> Vec<TagRow> {
    let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
    for entry in entries {
        for (tag, count) in &entry.tags {
            *counts.entry(tag).or_default() += *count;
        }
        if entry.no_exam > 0 {
            *counts.entry(NO_EXAM).or_default() += entry.no_exam;
        }
    }
    // "No exam" answers how hard the exam is, and a grade that rests on
    // attendance answers how attendance counts: those questions were not
    // asked then.
    let row_of = |tag: &str| match tag {
        NO_EXAM => Some("exam"),
        _ => tags::tag(tag).map(|tag| tag.row.as_str()),
    };
    let (bring, answers): (Vec<_>, Vec<_>) = counts
        .into_iter()
        .partition(|(tag, _)| row_of(tag) == Some("bring"));
    let mut rows: BTreeMap<(usize, &str), Vec<TagCount>> = BTreeMap::new();
    for (tag, count) in answers {
        let Some(row) = row_of(tag) else { continue };
        let answer = |tag: &str| TagCount {
            tag: tag.to_owned(),
            count,
            share: 0.,
            details: Vec::new(),
        };
        if tag == ATTENDANCE {
            let row = (tags::row_order("attendance"), "attendance");
            rows.entry(row).or_default().push(answer(tag));
        }
        let row = (tags::row_order(row), row);
        rows.entry(row).or_default().push(answer(tag));
    }
    let lengths = lengths(entries);
    if !lengths.is_empty() {
        let holders = ["basis.final-report", "work.report"];
        attach(&mut rows, &holders, lengths);
    }
    let bring: Vec<TagDetail> = bring
        .into_iter()
        .map(|(tag, count)| TagDetail::Bring { tag: tag.to_owned(), count })
        .collect();
    if !bring.is_empty() {
        attach(&mut rows, &["exam.open"], bring);
    }
    let people = entries.iter().map(|entry| entry.people).sum();
    rows.into_iter()
        .map(|((_, row), mut tags)| {
            for tag in &mut tags {
                tag.share = share(tag.count, people);
            }
            tags.sort_by_key(|tag| (std::cmp::Reverse(tag.count), tags::tag_order(&tag.tag)));
            TagRow { row: row.to_owned(), tags }
        })
        .collect()
}

/// Puts `details` under the first of `holders` someone mentioned. Whoever
/// gave the details meant the last one, where no one did.
fn attach(
    rows: &mut BTreeMap<(usize, &str), Vec<TagCount>>,
    holders: &[&str],
    details: Vec<TagDetail>,
) {
    for holder in holders {
        if let Some(tag) = rows.values_mut().flatten().find(|tag| tag.tag == *holder) {
            tag.details = details;
            return;
        }
    }
    let Some(tag) = holders.last().and_then(|holder| tags::tag(holder)) else {
        return;
    };
    // One person may have given several of the details.
    let most = details
        .iter()
        .map(|detail| match detail {
            TagDetail::Length { count, .. } | TagDetail::Bring { count, .. } => *count,
        })
        .max()
        .unwrap_or(0);
    rows.entry((tags::row_order(&tag.row), &tag.row))
        .or_default()
        .push(TagCount {
            tag: tag.id.clone(),
            count: most,
            share: 0.,
            details,
        });
}

/// One line for each kind of report and unit, as a range of what was said.
fn lengths(entries: &[&Entry<'_>]) -> Vec<TagDetail> {
    type Range = (Option<u32>, Option<u32>, u32);
    let mut ranges: BTreeMap<(ReportKind, LengthUnit), Range> = BTreeMap::new();
    for entry in entries {
        for length in &entry.lengths {
            ranges
                .entry((length.report, length.unit))
                .and_modify(|(low, high, count)| {
                    // An open end leaves the range open.
                    *low = low.zip(length.low).map(|(a, b)| a.min(b));
                    *high = high.zip(length.high).map(|(a, b)| a.max(b));
                    *count += length.count;
                })
                .or_insert((length.low, length.high, length.count));
        }
    }
    ranges
        .into_iter()
        .map(|((report, unit), (low, high, count))| TagDetail::Length {
            report,
            unit,
            low,
            high,
            count,
        })
        .collect()
}
