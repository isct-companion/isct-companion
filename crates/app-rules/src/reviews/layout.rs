//! How a subject page lays out its answers: opposite ones as one bar with two
//! sides, the others in three groups. Shells draw the places given here.
use super::{
    model::{OpposedRow, Segment, TagGroup, TagRow},
    tags,
};

/// An exam no one named is an answer to how hard it is.
pub(super) const NO_EXAM: &str = "grade.no-exam";
/// A grade that rests on attendance is one to how attendance counts.
pub(super) const ATTENDANCE: &str = "basis.attendance";

/// The questions with opposite answers, as the page lists them: the row, the
/// left answer, the one in between, and on the right what students hope for,
/// where the grades beside it have the high marks too.
const OPPOSED: [(&str, &str, Option<&str>, &str); 8] = [
    ("recommend", "all.not-rec", None, "all.recommend"),
    ("teaching", "class.unclear", Some("class.clear-mid"), "class.clear"),
    ("score", "grade.strict", Some("grade.score-mid"), "grade.generous"),
    ("credit", "grade.credit-hard", Some("grade.credit-mid"), "grade.credit-easy"),
    ("exam", "exam.hard", Some("exam.normal"), "exam.easy"),
    ("workload", "work.heavy", Some("work.normal"), "work.light"),
    ("attendance", "class.att-must", Some("class.att-some"), "class.att-none"),
    ("pastPapers", "exam.past-unlike", None, "exam.past-like"),
];

/// The groups of the other answers, with the rows each gathers.
const GROUPS: [(&str, &[&str]); 3] = [
    ("basis", &["basis", "grading"]),
    ("exam", &["exam", "examForm", "materials", "pastPapers", "examWeight"]),
    ("class", &["work", "class", "teachers"]),
];

/// Where a bar has an answer, left to right; the form offers them that way.
pub(super) fn side(tag: &str) -> Option<usize> {
    let sides = |(_, left, middle, right): &(&str, &str, Option<&str>, &str)| {
        [Some(*left), *middle, Some(*right)]
            .iter()
            .position(|side| *side == Some(tag))
    };
    OPPOSED.iter().find_map(sides)
}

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
            .extend(row.tags.into_iter().filter(|tag| side(&tag.tag).is_none()));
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
