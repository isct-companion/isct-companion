//! The review file every member downloads, and the pages built from it on the
//! device: which subject a person looks at never leaves it.
use super::{
    counts::{by_year, compared, periods, rows, speaks_of_exam, without_exam, Entry, PastLength},
    model::*,
};
use crate::text::search::{searchable, squeezed, SearchText};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The file's shape; the service writes no other (`publication.ts`).
const FORMAT: u32 = 2;
/// What a row of the course finder compares, in this order.
const BRIEF_ROWS: [&str; 4] = ["score", "exam", "workload", "attendance"];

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
pub(crate) struct Names {
    pub(crate) ja: String,
    pub(crate) en: Option<String>,
    /// The search text of both.
    #[serde(skip)]
    pub(crate) search: SearchText,
    /// Both, by which matches are ranked (`rank`).
    #[serde(skip)]
    pub(crate) ranked: Vec<String>,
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
    pub(crate) names: HashMap<String, Names>,
    /// What the list shows of each subject, counted once: every search reads
    /// it for every subject.
    counted: HashMap<String, Counted>,
}

/// What stood out about each teacher or group who gave a subject.
pub(crate) struct Counted {
    pub(crate) leaders: Vec<Leaders>,
    /// Of recent years, newest first.
    briefs: Vec<ReviewBrief>,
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

/// By its day alone: a search's context is printed with the file it reads.
impl std::fmt::Debug for ReviewFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewFile")
            .field("day", &self.day)
            .finish_non_exhaustive()
    }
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
        let mut names = contents.names;
        for names in names.values_mut() {
            let both = std::iter::once(&names.ja).chain(&names.en);
            names.search = SearchText::of(both.clone());
            names.ranked = both.map(|name| squeezed(&searchable(name))).collect();
        }
        let mut file = Self {
            day: contents.day,
            subjects,
            names,
            counted: HashMap::new(),
        };
        let counted = file.subjects.keys();
        file.counted = counted.map(|id| (id.clone(), file.count(id))).collect();
        Some(file)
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
                year: Some(class.year),
                teachers: sorted(&class.teachers),
                people: class.people.unwrap_or(most),
                singled_out: class.people.is_none(),
                no_exam: without_exam(&tags),
                tags,
                lengths: class.lengths.clone(),
                grades: class.grades,
                passed: class.passed,
                text: None,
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
            // Whoever answered what the grade rests on and named no exam said
            // that there is none. A tag the model added answers nothing for them.
            let chosen: Vec<_> = review.tags.iter().map(|tag| (tag.as_str(), 1)).collect();
            let no_exam = match said.iter().any(|tag| speaks_of_exam(tag)) {
                true => 0,
                false => without_exam(&chosen),
            };
            Entry {
                year: review.year,
                teachers: sorted(review.teachers.as_deref().unwrap_or_default()),
                people: 1,
                singled_out: false,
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
                text: review.text.then_some(review.id.as_str()),
                no_exam,
            }
        });
        let grades = subject.grades.iter().map(|grades| Entry {
            year: None,
            teachers: sorted(grades.teachers.as_deref().unwrap_or_default()),
            people: 0,
            singled_out: false,
            tags: Vec::new(),
            lengths: Vec::new(),
            grades: Some(grades.counts),
            passed: 0,
            text: None,
            no_exam: 0,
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
                let periods = periods(&entries);
                TeacherBlock {
                    this_class: teachers
                        .iter()
                        .any(|name| class.iter().any(|ours| ours == name)),
                    teachers: teachers.into_iter().map(str::to_owned).collect(),
                    compared: compared(&periods),
                    periods,
                }
            })
            .collect();
        let newest = |block: &TeacherBlock| {
            let years = block.periods.iter().filter_map(|period| period.year);
            years.max()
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
        let briefs = self.counted(subject).map(|counted| &counted.briefs);
        briefs
            .into_iter()
            .flatten()
            .filter(|brief| class.iter().any(|name| brief.teachers.contains(name)))
            .cloned()
            .collect()
    }

    /// Whether `tag` holds for one of a class's teachers in recent years, as
    /// `briefs` shows it.
    pub(crate) fn said(&self, subject: &str, class: &[String], tag: BrowseTag) -> bool {
        self.counted(subject).is_some_and(|counted| {
            let own = |leaders: &&Leaders| class.iter().any(|name| leaders.teachers.contains(name));
            counted
                .leaders
                .iter()
                .filter(|leaders| leaders.recent)
                .filter(own)
                .any(|leaders| leaders.say(tag))
        })
    }

    pub(crate) fn counted(&self, subject: &str) -> Option<&Counted> {
        self.counted.get(subject)
    }

    fn count(&self, subject: &str) -> Counted {
        let groups = self.groups(subject, &BTreeSet::new());
        let mut leaders = Vec::new();
        let mut briefs = Vec::new();
        for (teachers, entries) in groups {
            let teachers: Vec<String> = teachers.into_iter().map(str::to_owned).collect();
            let (recent, early): (Vec<_>, Vec<_>) =
                entries.iter().partition(|entry| entry.recent());
            let answers = rows(if recent.is_empty() { &early } else { &recent });
            if !recent.is_empty() {
                briefs.push(ReviewBrief {
                    teachers: teachers.clone(),
                    people: by_year(recent.iter().map(|entry| entry.years(entry.people))),
                    rows: BRIEF_ROWS
                        .iter()
                        .filter_map(|wanted| answers.iter().find(|row| row.row == *wanted).cloned())
                        .collect(),
                });
            }
            let first = |row: TagRow| Some((row.row, row.tags.into_iter().next()?.tag));
            leaders.push(Leaders {
                teachers,
                people: entries
                    .iter()
                    .filter(|entry| !entry.singled_out)
                    .map(|entry| entry.people)
                    .sum(),
                recent: !recent.is_empty(),
                answers: answers.into_iter().filter_map(first).collect(),
            });
        }
        briefs
            .sort_by_key(|brief| std::cmp::Reverse(brief.people.first().and_then(|new| new.year)));
        Counted { leaders, briefs }
    }
}

/// One teacher or group, and the answer most people gave on each row.
pub(crate) struct Leaders {
    pub(crate) teachers: Vec<String>,
    /// Who said it, of all years, each counted under one of the leaders.
    pub(crate) people: u32,
    /// Of the years after 2021; of the earlier ones where there is no other.
    recent: bool,
    pub(crate) answers: BTreeMap<String, String>,
}
