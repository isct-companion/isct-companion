//! The review file every member downloads, and the course page built from
//! it on the device: which subject a person looks at never leaves it.
use super::model::*;
use super::tags;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Years up to this one are shown apart (`ReviewSource::PastEarly`).
const EARLY_UNTIL: u16 = 2021;
/// The bands the service counts scores in (its `publication.ts`).
const GRADE_BANDS: [&str; 7] = ["0–59", "60–69", "70–79", "80–84", "85–89", "90–94", "95–100"];
/// A view shows once this many people of one block mention it.
const VIEW_PEOPLE: u32 = 2;

#[derive(Clone, Deserialize)]
pub(super) struct PastRow {
    pub(super) subject: String,
    pub(super) year: u16,
    #[serde(default)]
    pub(super) teachers: Vec<String>,
    pub(super) teacher: Option<String>,
    pub(super) tag: String,
    pub(super) count: u32,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AppRow {
    pub(super) id: String,
    pub(super) subject: String,
    pub(super) tags: Vec<String>,
    pub(super) ai: Vec<String>,
    pub(super) year: Option<u16>,
    pub(super) teachers: Option<Vec<String>>,
    pub(super) text: bool,
}

#[derive(Clone, Deserialize)]
pub(super) struct Names {
    pub(super) ja: String,
    pub(super) en: Option<String>,
}

#[derive(Clone, Deserialize)]
pub(super) struct ReviewFile {
    pub(super) day: String,
    pub(super) past: Vec<PastRow>,
    pub(super) reviews: Vec<AppRow>,
    pub(super) scores: BTreeMap<String, Vec<u32>>,
    pub(super) names: BTreeMap<String, Names>,
}

/// Past classes by year and teachers, with how many said each tag.
type PastClasses<'a> = BTreeMap<(u16, Vec<&'a str>), Vec<(&'a str, u32)>>;

/// One person's or one past class's say about a subject, as the page
/// counts it.
struct Entry<'a> {
    source: ReviewSource,
    year: Option<u16>,
    teachers: Vec<&'a str>,
    /// Tags with how many said each.
    tags: Vec<(&'a str, u32)>,
    /// How many people at least: a review is one; a past class counts its
    /// largest tag.
    people: u32,
}

impl ReviewFile {
    fn entries(&self, subject: &str, hidden: &BTreeSet<String>) -> Vec<Entry<'_>> {
        let mut entries = Vec::new();
        let mut classes: PastClasses<'_> = BTreeMap::new();
        for row in self.past.iter().filter(|row| row.subject == subject) {
            let teachers = row
                .teacher
                .as_deref()
                .map(|one| vec![one])
                .unwrap_or_else(|| row.teachers.iter().map(String::as_str).collect());
            classes.entry((row.year, teachers)).or_default().push((&row.tag, row.count));
        }
        for ((year, teachers), tags) in classes {
            entries.push(Entry {
                source: if year <= EARLY_UNTIL { ReviewSource::PastEarly } else { ReviewSource::Past },
                year: Some(year),
                people: tags.iter().map(|(_, count)| *count).max().unwrap_or(0),
                teachers,
                tags,
            });
        }
        for review in self.reviews.iter().filter(|row| row.subject == subject && !hidden.contains(&row.id)) {
            let tags: BTreeSet<&str> = review.tags.iter().chain(&review.ai).map(String::as_str).collect();
            entries.push(Entry {
                source: ReviewSource::App,
                year: review.year,
                teachers: review.teachers.iter().flatten().map(String::as_str).collect(),
                tags: tags.into_iter().map(|tag| (tag, 1)).collect(),
                people: 1,
            });
        }
        entries
    }

    pub(super) fn title(&self, subject: &str, english: bool) -> Option<String> {
        self.names
            .get(subject)
            .map(|names| if english { names.en.clone().unwrap_or_else(|| names.ja.clone()) } else { names.ja.clone() })
    }

    /// The subject's page. `class` is the teachers of the class it was opened
    /// from; `teacher` narrows a page opened without one.
    pub(super) fn page(
        &self,
        subject: &str,
        class: &[String],
        teacher: Option<&str>,
        hidden: &BTreeSet<String>,
    ) -> (Vec<TeacherBlock>, Vec<String>, Option<GradeBands>, u32) {
        let entries = self.entries(subject, hidden);
        let mut teachers: Vec<String> = entries
            .iter()
            .flat_map(|entry| entry.teachers.iter().map(|name| name.to_string()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        teachers.retain(|name| !name.is_empty());
        let group = |entry: &Entry<'_>| {
            if entry.teachers.is_empty() {
                TeacherGroup::NoTeacher
            } else if class.is_empty() {
                TeacherGroup::All
            } else if entry.teachers.iter().any(|name| class.iter().any(|ours| ours == name)) {
                TeacherGroup::ThisClass
            } else {
                TeacherGroup::OtherTeachers
            }
        };
        let mut blocks = Vec::new();
        for kind in [TeacherGroup::ThisClass, TeacherGroup::All, TeacherGroup::OtherTeachers, TeacherGroup::NoTeacher] {
            let members: Vec<&Entry<'_>> = entries
                .iter()
                .filter(|entry| group(entry) == kind)
                .filter(|entry| teacher.is_none_or(|name| entry.teachers.contains(&name)))
                .collect();
            if members.is_empty() {
                continue;
            }
            let named: BTreeSet<&str> = members.iter().flat_map(|entry| entry.teachers.iter().copied()).collect();
            let sources = [ReviewSource::Past, ReviewSource::App, ReviewSource::PastEarly]
                .into_iter()
                .filter_map(|source| block(source, members.iter().copied().filter(|entry| entry.source == source)))
                .collect();
            blocks.push(TeacherBlock {
                group: kind,
                teachers: named.into_iter().map(str::to_owned).collect(),
                sources,
            });
        }
        let grades = self.scores.get(subject).map(|counts| {
            let total = counts.iter().sum();
            GradeBands {
                counts: counts.clone(),
                labels: GRADE_BANDS.iter().map(|band| (*band).to_owned()).collect(),
                total,
                few: total < 5,
            }
        });
        let texts = self
            .reviews
            .iter()
            .filter(|row| row.subject == subject && row.text && !hidden.contains(&row.id))
            .count() as u32;
        (blocks, teachers, grades, texts)
    }

    /// People and the tags most of them agree on, per row: what the list
    /// shows and filters by.
    pub(super) fn summary(&self, subject: &str) -> (u32, BTreeMap<&'static str, String>) {
        let entries = self.entries(subject, &BTreeSet::new());
        let people = entries.iter().map(|entry| entry.people).sum();
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        for entry in &entries {
            for (tag, count) in &entry.tags {
                *counts.entry((*tag).to_owned()).or_default() += count;
            }
        }
        let mut leaders: BTreeMap<&'static str, (String, u32)> = BTreeMap::new();
        for (tag, count) in counts {
            let Some(row) = tags::tag(&tag).map(|tag| tag.row.as_str()) else { continue };
            if !tags::single(row) || (tags::is_view(&tag) && count < VIEW_PEOPLE) {
                continue;
            }
            let leader = leaders.entry(row).or_insert((tag.clone(), 0));
            if count > leader.1 {
                *leader = (tag, count);
            }
        }
        (people, leaders.into_iter().map(|(row, (tag, _))| (row, tag)).collect())
    }
}

fn block<'a>(source: ReviewSource, entries: impl Iterator<Item = &'a Entry<'a>>) -> Option<SourceBlock> {
    let entries: Vec<&Entry<'_>> = entries.collect();
    if entries.is_empty() {
        return None;
    }
    let mut counts: BTreeMap<&str, (u32, BTreeMap<Option<u16>, u32>)> = BTreeMap::new();
    for entry in &entries {
        for (tag, count) in &entry.tags {
            let slot = counts.entry(tag).or_default();
            slot.0 += count;
            *slot.1.entry(entry.year).or_default() += count;
        }
    }
    let mut held_back = false;
    let mut rows: BTreeMap<(usize, String), Vec<TagCount>> = BTreeMap::new();
    for (tag, (count, years)) in counts {
        if tags::is_view(tag) && count < VIEW_PEOPLE {
            held_back = true;
            continue;
        }
        let Some(row) = tags::tag(tag).map(|tag| tag.row.clone()) else { continue };
        rows.entry((tags::row_order(&row), row)).or_default().push(TagCount {
            tag: tag.to_owned(),
            count,
            years: years.into_iter().map(|(year, count)| YearCount { year, count }).collect(),
        });
    }
    let years: Vec<u16> = entries.iter().filter_map(|entry| entry.year).collect();
    Some(SourceBlock {
        source,
        people: entries.iter().map(|entry| entry.people).sum(),
        first_year: years.iter().min().copied(),
        last_year: years.iter().max().copied(),
        rows: rows
            .into_iter()
            .map(|((_, row), mut tags)| {
                tags.sort_by_key(|tag| std::cmp::Reverse(tag.count));
                TagRow { row, tags }
            })
            .collect(),
        views_held_back: held_back,
    })
}
