//! The review file every member downloads, and the pages built from it on the
//! device: which subject a person looks at never leaves it.
use super::{model::*, tags};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The file's shape; the service writes no other (`publication.ts`).
const FORMAT: u32 = 2;
/// Years up to this one are shown apart: many exams were online.
const EARLY_UNTIL: u16 = 2021;
/// The bands the service counts marks in.
const BANDS: [&str; 5] = ["fail", "60", "70", "80", "90"];
/// Fewer people than this may not speak for the class.
const FEW: u32 = 5;
/// What a row of the course finder compares, in this order.
const BRIEF_ROWS: [&str; 4] = ["score", "exam", "workload", "attendance"];
const EXAMS: [&str; 2] = ["basis.final-exam", "basis.midterm-exam"];
const NO_EXAM: &str = "grade.no-exam";

/// Everything said of one year's classes with the same teachers.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PastClass {
    subject: String,
    year: u16,
    teachers: Vec<String>,
    /// How many answered; none where a text singled out one of the teachers.
    people: Option<u32>,
    tags: BTreeMap<String, u32>,
    grades: Option<[u32; 5]>,
    #[serde(default)]
    passed: u32,
    #[serde(default)]
    lengths: Vec<PastLength>,
}

#[derive(Clone, Deserialize)]
struct PastLength {
    report: ReportKind,
    unit: LengthUnit,
    low: Option<u32>,
    high: Option<u32>,
    count: u32,
}

#[derive(Clone, Deserialize)]
struct AppReview {
    id: String,
    subject: String,
    tags: Vec<String>,
    ai: Vec<String>,
    year: Option<u16>,
    teachers: Option<Vec<String>>,
    text: bool,
}

/// Marks of a subject under one set of teachers. The service names no review
/// they belong to.
#[derive(Clone, Deserialize)]
struct AppGrades {
    subject: String,
    teachers: Option<Vec<String>>,
    counts: [u32; 5],
}

#[derive(Clone, Deserialize)]
pub(super) struct Names {
    pub(super) ja: String,
    pub(super) en: Option<String>,
}

#[derive(Deserialize)]
struct Contents {
    format: u32,
    day: String,
    past: Vec<PastClass>,
    reviews: Vec<AppReview>,
    grades: Vec<AppGrades>,
    names: HashMap<String, Names>,
}

#[derive(Default)]
struct Subject {
    past: Vec<PastClass>,
    reviews: Vec<AppReview>,
    grades: Vec<AppGrades>,
}

/// The file, by subject.
pub struct ReviewFile {
    pub day: String,
    subjects: HashMap<String, Subject>,
    pub(super) names: HashMap<String, Names>,
}

/// One review, one past class or one subject's marks, as the pages count it.
struct Entry<'a> {
    source: ReviewSource,
    year: Option<u16>,
    teachers: Vec<&'a str>,
    people: u32,
    tags: Vec<(&'a str, u32)>,
    lengths: Vec<PastLength>,
    grades: Option<[u32; 5]>,
    passed: u32,
}

impl Entry<'_> {
    fn early(&self) -> bool {
        self.year.is_some_and(|year| year <= EARLY_UNTIL)
    }

    fn years(&self, count: u32) -> YearCount {
        YearCount {
            year: self.year,
            source: self.source,
            count,
        }
    }
}

/// A form's answer on the report's length as the range it stands for.
fn stated_length(tag: &str) -> Option<(Option<u32>, Option<u32>)> {
    match tag {
        "report.to-1000" => Some((None, Some(1000))),
        "report.to-2000" => Some((Some(1000), Some(2000))),
        "report.to-4000" => Some((Some(2000), Some(4000))),
        "report.over-4000" => Some((Some(4000), None)),
        _ => None,
    }
}

fn sorted(names: &[String]) -> Vec<&str> {
    let names: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    names.into_iter().collect()
}

impl ReviewFile {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let contents: Contents = serde_json::from_slice(bytes)
            .ok()
            .filter(|contents: &Contents| contents.format == FORMAT)?;
        let mut subjects: HashMap<String, Subject> = HashMap::new();
        for class in contents.past {
            let subject = subjects.entry(class.subject.clone()).or_default();
            subject.past.push(class);
        }
        for review in contents.reviews {
            let subject = subjects.entry(review.subject.clone()).or_default();
            subject.reviews.push(review);
        }
        for grades in contents.grades {
            let subject = subjects.entry(grades.subject.clone()).or_default();
            subject.grades.push(grades);
        }
        Some(Self {
            day: contents.day,
            subjects,
            names: contents.names,
        })
    }

    /// What was said of a subject, by the teachers it was said of.
    fn groups(
        &self,
        subject: &str,
        hidden: &BTreeSet<String>,
    ) -> BTreeMap<Vec<&str>, Vec<Entry<'_>>> {
        let mut groups: BTreeMap<Vec<&str>, Vec<Entry<'_>>> = BTreeMap::new();
        let Some(subject) = self.subjects.get(subject) else {
            return groups;
        };
        let past = subject.past.iter().map(|class| {
            let tags: Vec<_> = class
                .tags
                .iter()
                .map(|(tag, count)| (tag.as_str(), *count))
                .collect();
            let most = tags.iter().map(|(_, count)| *count).max().unwrap_or(0);
            Entry {
                source: ReviewSource::Past,
                year: Some(class.year),
                teachers: sorted(&class.teachers),
                people: class.people.unwrap_or(most),
                tags,
                lengths: class.lengths.clone(),
                grades: class.grades,
                passed: class.passed,
            }
        });
        let reviews = subject
            .reviews
            .iter()
            .filter(|review| !hidden.contains(&review.id));
        let reviews = reviews.map(|review| {
            let said: BTreeSet<&str> = review
                .tags
                .iter()
                .chain(&review.ai)
                .map(String::as_str)
                .collect();
            let length = said.iter().find_map(|tag| stated_length(tag));
            Entry {
                source: ReviewSource::App,
                year: review.year,
                teachers: sorted(review.teachers.as_deref().unwrap_or_default()),
                people: 1,
                tags: said
                    .into_iter()
                    .filter(|tag| stated_length(tag).is_none())
                    .map(|tag| (tag, 1))
                    .collect(),
                lengths: length
                    .map(|(low, high)| PastLength {
                        report: ReportKind::Final,
                        unit: LengthUnit::Characters,
                        low,
                        high,
                        count: 1,
                    })
                    .into_iter()
                    .collect(),
                grades: None,
                passed: 0,
            }
        });
        let grades = subject.grades.iter().map(|grades| Entry {
            source: ReviewSource::App,
            year: None,
            teachers: sorted(grades.teachers.as_deref().unwrap_or_default()),
            people: 0,
            tags: Vec::new(),
            lengths: Vec::new(),
            grades: Some(grades.counts),
            passed: 0,
        });
        for entry in past.chain(reviews).chain(grades) {
            groups
                .entry(entry.teachers.clone())
                .or_default()
                .push(entry);
        }
        groups
    }

    pub fn title(&self, subject: &str, english: bool) -> Option<String> {
        let names = self.names.get(subject)?;
        Some(match &names.en {
            Some(en) if english => en.clone(),
            _ => names.ja.clone(),
        })
    }

    /// The teachers anyone named for a subject.
    pub fn teachers(&self, subject: &str) -> Vec<String> {
        let groups = self.groups(subject, &BTreeSet::new());
        let names: BTreeSet<&str> = groups.into_keys().flatten().collect();
        names.into_iter().map(str::to_owned).collect()
    }

    /// How many reviews of a subject have a text.
    pub fn texts(&self, subject: &str, hidden: &BTreeSet<String>) -> u32 {
        self.subjects.get(subject).map_or(0, |subject| {
            let texts = subject.reviews.iter().filter(|review| review.text);
            texts.filter(|review| !hidden.contains(&review.id)).count() as u32
        })
    }

    /// A subject's blocks. `class` is the teachers of the class the page was
    /// opened from: blocks that share one of them come first.
    pub fn blocks(
        &self,
        subject: &str,
        class: &[String],
        hidden: &BTreeSet<String>,
    ) -> Vec<TeacherBlock> {
        let mut blocks: Vec<TeacherBlock> = self
            .groups(subject, hidden)
            .into_iter()
            .map(|(teachers, entries)| {
                let (early, recent): (Vec<_>, Vec<_>) = entries.into_iter().partition(Entry::early);
                TeacherBlock {
                    this_class: teachers
                        .iter()
                        .any(|name| class.iter().any(|ours| ours == name)),
                    teachers: teachers.into_iter().map(str::to_owned).collect(),
                    periods: [(recent, false), (early, true)]
                        .into_iter()
                        .filter(|(entries, _)| !entries.is_empty())
                        .map(|(entries, early)| period(&entries, early))
                        .collect(),
                }
            })
            .collect();
        let newest = |block: &TeacherBlock| {
            let people = block.periods.iter().flat_map(|period| &period.people);
            people.filter_map(|people| people.year).max()
        };
        blocks.sort_by_key(|block| {
            std::cmp::Reverse((block.this_class, !block.teachers.is_empty(), newest(block)))
        });
        blocks
    }

    /// What was said of a class's own teachers in recent years, apart for
    /// each teacher or group. Empty when no one reviewed them: other teachers'
    /// reviews never stand in.
    pub fn briefs(&self, subject: &str, class: &[String]) -> Vec<ReviewBrief> {
        self.blocks(subject, class, &BTreeSet::new())
            .into_iter()
            .filter(|block| block.this_class)
            .filter_map(|block| {
                let period = block.periods.into_iter().find(|period| !period.early)?;
                Some(ReviewBrief {
                    teachers: block.teachers,
                    people: period.people,
                    few: period.few,
                    rows: BRIEF_ROWS
                        .iter()
                        .filter_map(|wanted| {
                            period.rows.iter().find(|row| row.row == *wanted).cloned()
                        })
                        .collect(),
                    grades: period.grades,
                })
            })
            .collect()
    }

    /// For the list: how many people reviewed a subject, and for each teacher
    /// or group the answer most of them gave on each question.
    pub(super) fn leaders(&self, subject: &str) -> (u32, Vec<Leaders>) {
        let groups = self.groups(subject, &BTreeSet::new());
        let people = groups.values().flatten().map(|entry| entry.people).sum();
        let leaders = groups
            .into_iter()
            .map(|(teachers, entries)| {
                let (early, recent): (Vec<_>, Vec<_>) = entries.into_iter().partition(Entry::early);
                let entries = if recent.is_empty() { early } else { recent };
                Leaders {
                    teachers: teachers.join("・"),
                    answers: rows(&entries)
                        .into_iter()
                        .filter_map(|row| {
                            let first = row.tags.into_iter().next()?;
                            Some((row.row, first.tag))
                        })
                        .collect(),
                }
            })
            .collect();
        (people, leaders)
    }
}

pub(super) struct Leaders {
    pub(super) teachers: String,
    /// The most given answer of each row.
    pub(super) answers: BTreeMap<String, String>,
}

/// `counts` with one entry for each year and source, newest first.
fn by_year(counts: impl IntoIterator<Item = YearCount>) -> Vec<YearCount> {
    let mut years: BTreeMap<_, u32> = BTreeMap::new();
    for YearCount { year, source, count } in counts {
        let key = (std::cmp::Reverse(year), source);
        *years.entry(key).or_default() += count;
    }
    years
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|((std::cmp::Reverse(year), source), count)| YearCount { year, source, count })
        .collect()
}

fn total(years: &[YearCount]) -> u32 {
    years.iter().map(|year| year.count).sum()
}

fn period(entries: &[Entry<'_>], early: bool) -> ReviewPeriod {
    let people = by_year(entries.iter().map(|entry| entry.years(entry.people)));
    let mut counts = [0; 5];
    let mut passed = 0;
    for entry in entries {
        passed += entry.passed;
        for (sum, count) in counts.iter_mut().zip(entry.grades.unwrap_or_default()) {
            *sum += count;
        }
    }
    let graded = counts.iter().sum::<u32>() + passed;
    ReviewPeriod {
        early,
        few: total(&people) < FEW,
        people,
        rows: rows(entries),
        grades: (graded > 0).then(|| GradeBands {
            bands: BANDS
                .iter()
                .zip(counts)
                .map(|(band, count)| GradeBand { band: (*band).to_owned(), count })
                .collect(),
            passed,
            total: graded,
            few: graded < FEW,
        }),
    }
}

fn rows(entries: &[Entry<'_>]) -> Vec<TagRow> {
    let mut counts: BTreeMap<&str, Vec<YearCount>> = BTreeMap::new();
    for entry in entries {
        for (tag, count) in &entry.tags {
            counts.entry(tag).or_default().push(entry.years(*count));
        }
        // Whoever named what the grade rests on and named no exam said that
        // there is none.
        let named = |tag: &str| entry.tags.iter().any(|(name, _)| *name == tag);
        let basis = entry
            .tags
            .iter()
            .filter(|(tag, _)| tags::tag(tag).is_some_and(|tag| tag.row == "basis"))
            .map(|(_, count)| *count)
            .max();
        if let Some(count) = basis {
            if !EXAMS.iter().any(|exam| named(exam)) && !named(NO_EXAM) {
                counts.entry(NO_EXAM).or_default().push(entry.years(count));
            }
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
    for (tag, years) in answers {
        let Some(row) = row_of(tag) else { continue };
        let years = by_year(years);
        let answer = |tag: &str| TagCount {
            tag: tag.to_owned(),
            count: total(&years),
            years: years.clone(),
            details: Vec::new(),
        };
        if tag == "basis.attendance" {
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
        .map(|(tag, years)| TagDetail::Bring {
            tag: tag.to_owned(),
            years: by_year(years),
        })
        .collect();
    if !bring.is_empty() {
        attach(&mut rows, &["exam.open"], bring);
    }
    rows.into_iter()
        .map(|((_, row), mut tags)| {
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
    let years = by_year(details.iter().flat_map(|detail| match detail {
        TagDetail::Length { years, .. } | TagDetail::Bring { years, .. } => years.clone(),
    }));
    rows.entry((tags::row_order(&tag.row), &tag.row))
        .or_default()
        .push(TagCount {
            tag: tag.id.clone(),
            count: total(&years),
            years,
            details,
        });
}

/// One line for each kind of report and unit, as a range of what was said.
fn lengths(entries: &[Entry<'_>]) -> Vec<TagDetail> {
    type Range = (Option<u32>, Option<u32>, Vec<YearCount>);
    let mut ranges: BTreeMap<(ReportKind, LengthUnit), Range> = BTreeMap::new();
    for entry in entries {
        for length in &entry.lengths {
            let years = entry.years(length.count);
            ranges
                .entry((length.report, length.unit))
                .and_modify(|(low, high, counts)| {
                    // An open end leaves the range open.
                    *low = low.zip(length.low).map(|(a, b)| a.min(b));
                    *high = high.zip(length.high).map(|(a, b)| a.max(b));
                    counts.push(years.clone());
                })
                .or_insert_with(|| (length.low, length.high, vec![years.clone()]));
        }
    }
    ranges
        .into_iter()
        .map(|((report, unit), (low, high, years))| TagDetail::Length {
            report,
            unit,
            low,
            high,
            years: by_year(years),
        })
        .collect()
}
