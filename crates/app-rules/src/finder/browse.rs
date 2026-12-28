//! The subject list of course reviews: this year's catalog and every reviewed subject, merged
//! by subject id and searched on the device, so no server learns what a
//! person looks for.
use crate::finder::catalog::{code_text, CatalogSubject};
use crate::finder::matching::IndexedCourse;
use crate::finder::FinderCatalog;
use crate::reviews::{
    tags, BrowseFilter, BrowsePage, BrowseRow, BrowseTag, BrowseTagCount, Leaders, ReviewFile,
};
use crate::text::locale::ContentLanguage;
use crate::text::search::{has_words, rank, searchable};
use crate::workspace::records::{array, text_or_empty as text};
use std::collections::{BTreeMap, BTreeSet};

/// What the list is built from on the device.
pub struct Sources<'a> {
    pub file: Option<&'a ReviewFile>,
    /// This year's.
    pub catalog: &'a FinderCatalog,
    /// The subjects taken this quarter.
    pub current: &'a [String],
}

pub fn page(sources: Sources<'_>, filter: &BrowseFilter, offset: u32, limit: u32) -> BrowsePage {
    let Sources { file, catalog, current } = sources;
    let english = catalog.language == ContentLanguage::En;
    let empty = CatalogSubject::default();
    let listed = catalog
        .listed
        .iter()
        .map(|(id, subject)| (id.as_str(), subject));
    // Reviewed in earlier years and not given in this one.
    let past = file.iter().flat_map(|file| file.names.keys());
    let past = past.filter(|id| !catalog.listed.contains_key(*id));
    let typed = searchable(&filter.query);
    let names = file.iter().flat_map(|file| file.names.values());
    let names: Vec<&str> = names.map(|names| names.search.as_str()).collect();
    let typed = catalog.respelled(&typed, &names).unwrap_or(typed);
    let mut tags = BrowseTag::ALL.map(|tag| (tag, 0));
    let mut reviewed = 0;
    let mut rows: Vec<(_, BrowseRow)> = Vec::new();
    for (id, subject) in listed.chain(past.map(|id| (id.as_str(), &empty))) {
        let codes = catalog.subjects.codes(id);
        let classes = subject.classes.iter().map(|at| &*catalog.courses[*at]);
        let given: Vec<&IndexedCourse> = classes.filter(|class| fits(filter, class)).collect();
        if (filter.department.is_some() || filter.quarter.is_some()) && given.is_empty() {
            continue;
        }
        let named = |class: &IndexedCourse| has_words(&[&class.haystack, &subject.codes], &typed);
        let all = subject.classes.iter();
        let matching = all.filter(|at| named(&catalog.courses[**at])).count();
        let mut found = given.iter().copied().filter(|class| named(class));
        let first = found.next();
        // The words mean classes the filters leave out.
        if matching > 0 && first.is_none() {
            continue;
        }
        // Words that fit some of its classes, and one the filters leave, mean
        // that class, and only what was said of its teachers.
        let class = first.filter(|_| matching < subject.classes.len() && found.next().is_none());
        let mut texts: Vec<&str> = given.iter().map(|class| class.haystack.as_str()).collect();
        let earlier = if subject.classes.is_empty() {
            code_text(codes)
        } else {
            String::new()
        };
        texts.extend([subject.codes.as_str(), earlier.as_str()]);
        let known = file.and_then(|file| file.names.get(id));
        texts.extend(known.map(|names| names.search.as_str()));
        if !has_words(&texts, &typed) {
            continue;
        }
        let counted = file.and_then(|file| file.counted(id));
        let leaders = counted.map_or(&[][..], |counted| &counted.leaders);
        let of_class = |leader: &&Leaders| {
            let own = |name| leader.teachers.contains(name);
            class.is_none_or(|class| class.reviewed_as.iter().any(own))
        };
        let leaders: Vec<&Leaders> = leaders.iter().filter(of_class).collect();
        let people = leaders.iter().map(|leader| leader.people).sum();
        let agreeing: Vec<&Leaders> = leaders
            .iter()
            .copied()
            .filter(|teacher| filter.tags.iter().all(|tag| teacher.say(*tag)))
            .collect();
        for (tag, count) in &mut tags {
            *count += u32::from(agreeing.iter().any(|teacher| teacher.say(*tag)));
        }
        if !filter.tags.is_empty() && agreeing.is_empty() {
            continue;
        }
        // Scores alone count too, without a number of people.
        reviewed += u32::from(!leaders.is_empty());
        if filter.reviewed && leaders.is_empty() {
            continue;
        }
        let matched = agreeing.iter().map(|teacher| teacher.teachers.join("・"));
        let known = known.map_or(&[][..], |names| &names.ranked);
        let rank = rank(&subject.names, &typed).min(rank(known, &typed));
        let row = BrowseRow {
            class_id: class.map(|class| text(&class.course, "id").to_owned()),
            current: current.iter().any(|current| current == id),
            title: if let Some(class) = class {
                text(&class.course, "title").to_owned()
            } else if subject.title.is_empty() {
                file.and_then(|file| file.title(id, english))
                    .unwrap_or_default()
            } else {
                subject.title.clone()
            },
            codes: codes.to_vec(),
            teachers: match class {
                Some(class) => array(&class.course, "instructors")
                    .iter()
                    .filter_map(|name| name.as_str().map(str::to_owned))
                    .collect(),
                None => subject.teachers.clone(),
            },
            people,
            tags: agreed(&leaders),
            matched_teachers: matched
                .filter(|name| !filter.tags.is_empty() && !name.is_empty())
                .collect(),
            subject: id.to_owned(),
        };
        rows.push((rank, row));
    }
    let first_current = typed.trim().is_empty();
    rows.sort_by(|(left_rank, left), (right_rank, right)| {
        let first = if first_current {
            right.current.cmp(&left.current)
        } else {
            left_rank.cmp(right_rank)
        };
        first
            .then_with(|| right.people.cmp(&left.people))
            .then_with(|| left.codes.first().cmp(&right.codes.first()))
    });
    let total = rows.len() as u32;
    BrowsePage {
        rows: rows
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|(_, row)| row)
            .collect(),
        total,
        reviewed,
        tags: tags
            .map(|(tag, count)| BrowseTagCount { tag, count })
            .into(),
        needs_identity: false,
    }
}

/// Whether the department and the quarter chosen give `class`.
fn fits(filter: &BrowseFilter, class: &IndexedCourse) -> bool {
    let unit = text(&class.course, "unitCode");
    let quarters = array(&class.course, "quarters");
    let given = |chosen: u8| {
        let name = format!("{chosen}Q");
        quarters.iter().any(|quarter| quarter == name.as_str())
    };
    filter
        .department
        .as_ref()
        .is_none_or(|chosen| chosen == unit)
        && filter.quarter.is_none_or(given)
}

/// Up to three facts on which no two teachers' reviews differ: a list row
/// names no teacher beside them.
fn agreed(leaders: &[&Leaders]) -> Vec<String> {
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
