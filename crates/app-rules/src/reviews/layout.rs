//! How a subject page lays out its answers: opposite ones as one bar with two
//! sides, the others in three groups. Shells draw the places given here.
use super::{
    model::{OpposedRow, Segment, TagCount, TagGroup, TagRow},
    tags,
};

/// An exam no one named is an answer to how hard it is.
pub(super) const NO_EXAM: &str = "grade.no-exam";
/// A grade that rests on attendance is one to how attendance counts.
pub(super) const ATTENDANCE: &str = "basis.attendance";

/// The questions with opposite answers, as the page lists them: the row, what
/// students hope for on the left, the answer in between, and the opposite.
const OPPOSED: [(&str, &str, Option<&str>, &str); 8] = [
    ("recommend", "all.recommend", None, "all.not-rec"),
    ("teaching", "class.clear", Some("class.clear-mid"), "class.unclear"),
    ("score", "grade.generous", Some("grade.score-mid"), "grade.strict"),
    ("credit", "grade.credit-easy", Some("grade.credit-mid"), "grade.credit-hard"),
    ("exam", "exam.easy", Some("exam.normal"), "exam.hard"),
    ("workload", "work.light", Some("work.normal"), "work.heavy"),
    ("attendance", "class.att-none", Some("class.att-some"), "class.att-must"),
    ("pastPapers", "exam.past-like", None, "exam.past-unlike"),
];

/// The groups of the other answers, with the rows each gathers.
const GROUPS: [(&str, &[&str]); 3] = [
    ("basis", &["basis", "grading"]),
    ("exam", &["exam", "examForm", "materials", "pastPapers", "examWeight"]),
    ("class", &["work", "class", "teachers"]),
];

/// `count` of `all`, 0 to 1.
pub(super) fn share(count: u32, all: u32) -> f32 {
    count.min(all) as f32 / all.max(1) as f32
}

/// The opposed questions someone answered. A bar's length is the share of
/// `people`, so one few answered stays short; the answer in between straddles
/// the centre.
pub(super) fn opposed(rows: &[TagRow], people: u32) -> Vec<OpposedRow> {
    let lay = |(id, left, middle, right): &(&str, &str, Option<&str>, &str)| {
        let row = rows.iter().find(|row| row.row == *id)?;
        let count = |wanted: &str| {
            let tag = row.tags.iter().find(|tag| tag.tag == wanted);
            tag.map_or(0, |tag| tag.count)
        };
        let between = middle.map_or(0, count);
        let answers = count(left) + between + count(right);
        if answers == 0 {
            return None;
        }
        // A text about one of several teachers says not how many were asked,
        // so answers may outnumber people.
        let half = |count: u32| share(count, people.max(answers)) / 2.;
        let edge = half(between) / 2.;
        let segment = |tag: &str, start: f32| Segment {
            tag: tag.to_owned(),
            count: count(tag),
            start,
            length: half(count(tag)),
        };
        Some(OpposedRow {
            row: row.row.clone(),
            left: segment(left, 0.5 - edge - half(count(left))),
            middle: middle
                .filter(|_| between > 0)
                .map(|tag| segment(tag, 0.5 - edge)),
            right: segment(right, 0.5 + edge),
        })
    };
    OPPOSED.iter().filter_map(lay).collect()
}

/// The answers without an opposite, most given first in each group.
pub(super) fn groups(rows: Vec<TagRow>) -> Vec<TagGroup> {
    let sided = |tag: &TagCount| {
        OPPOSED.iter().any(|(_, left, middle, right)| {
            [Some(*left), *middle, Some(*right)].contains(&Some(&tag.tag))
        })
    };
    let mut groups = GROUPS.map(|(group, _)| TagGroup {
        group: group.to_owned(),
        tags: Vec::new(),
    });
    for row in rows {
        let Some(at) = GROUPS
            .iter()
            .position(|(_, rows)| rows.contains(&row.row.as_str()))
        else {
            continue;
        };
        groups[at]
            .tags
            .extend(row.tags.into_iter().filter(|tag| !sided(tag)));
    }
    for group in &mut groups {
        group
            .tags
            .sort_by_key(|tag| (std::cmp::Reverse(tag.count), tags::tag_order(&tag.tag)));
    }
    groups
        .into_iter()
        .filter(|group| !group.tags.is_empty())
        .collect()
}
