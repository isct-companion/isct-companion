//! Which courses of the catalog meet the conditions, and what a typed word
//! offers.
use crate::finder::conditions::{
    condition, factors_of, level_filter, lower, normalized, starts_level_filter, vocabulary,
    Condition, Factor, Filter,
};
use crate::finder::contracts::{FinderRowView, Suggestion};
use crate::finder::personal::{mark_strength, recommendation, weekly};
use crate::finder::FinderContext;
use crate::rooms::Rooms;
use crate::schedule::course_rooms::{printed_room, slots};
use crate::text::locale::Localized;
use crate::workspace::contracts::{Offering, ScheduleEntry};
use crate::workspace::versions::canonical_numbers;
use serde::Serialize;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// An offering of the catalog, with the lowercase text of both languages a typed
/// word is looked up in, built once per catalog rather than per search.
pub(crate) struct IndexedCourse {
    pub offering: Offering,
    /// The row a page lists, as the shells receive it (`ShownOffering`): the same
    /// for every search, so it is made once.
    pub shown: Arc<Value>,
    haystack: String,
    teachers: Vec<String>,
    /// Every way to write its rooms (`Rooms::spellings`).
    rooms: Vec<String>,
}

/// An offering with its names and rooms in the content language, the rooms of
/// one slot together.
#[derive(Serialize)]
struct ShownOffering<'a> {
    #[serde(flatten)]
    offering: &'a Offering,
    title: &'a str,
    instructors: Vec<&'a str>,
    schedule: Vec<ShownSlot>,
}

#[derive(Serialize)]
struct ShownSlot {
    #[serde(flatten)]
    slot: ScheduleEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<String>,
}

impl<'a> ShownOffering<'a> {
    fn new(offering: &'a Offering, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let instructors = offering.instructors.iter();
        let schedule = slots(offering).map(|(slot, printed)| ShownSlot {
            slot: slot.without_room(),
            room: (!printed.is_empty()).then(|| rooms.label(&printed)),
        });
        Self {
            offering,
            title: offering.title.pick(language).unwrap_or_default(),
            instructors: instructors.filter_map(|name| name.pick(language)).collect(),
            schedule: schedule.collect(),
        }
    }
}

impl IndexedCourse {
    pub(crate) fn new(offering: Offering, rooms: &Rooms) -> Self {
        let mut shown =
            serde_json::to_value(ShownOffering::new(&offering, rooms)).unwrap_or_default();
        canonical_numbers(&mut shown);

        let teachers = offering.instructors.iter().flat_map(both);
        let printed = offering.schedule.iter().filter_map(printed_room);
        Self {
            shown: Arc::new(shown),
            haystack: searchable(&offering),
            teachers: teachers.map(lower).collect(),
            rooms: printed.flat_map(|room| rooms.spellings(room)).collect(),
            offering,
        }
    }
}

/// A name in the languages it has.
fn both(name: &Localized) -> impl Iterator<Item = &str> {
    let names = [name.ja.as_deref(), name.en.as_deref()];
    names.into_iter().flatten().filter(|name| !name.is_empty())
}

fn searchable(offering: &Offering) -> String {
    let code = Some(offering.code.as_str()).filter(|code| !code.is_empty());
    let names = both(&offering.title).chain(offering.instructors.iter().flat_map(both));
    lower(&code.into_iter().chain(names).collect::<Vec<_>>().join(" "))
}

fn course_level(code: &str) -> Option<u64> {
    let (_, code) = code.split_once('.')?;
    let digit = code.chars().nth(1)?.to_digit(10)?;
    (digit != 0).then_some(u64::from(digit) * 100)
}

impl IndexedCourse {
    fn meets(&self, condition: &Condition, ctx: &FinderContext) -> bool {
        let offering = &self.offering;
        let code = offering.code.as_str();
        let mark = || recommendation(&ctx.recommended, code);
        match &condition.filter {
            Filter::Teacher(name) => self.teachers.iter().any(|own| own.contains(name)),
            Filter::Room(room) => {
                let room = crate::rooms::key(room);
                self.rooms.iter().any(|own| own.contains(&room))
            }
            Filter::Time(time) => weekly(offering).any(|(day, (first, last))| {
                time.day.is_none_or(|wanted| wanted == day)
                    && time
                        .from
                        .is_none_or(|from| first <= time.to.unwrap_or(from) && from <= last)
            }),
            Filter::Code(wanted) => code == wanted,
            Filter::CodePrefix(start) => code.starts_with(start),
            Filter::Level(level) => course_level(code) == Some(*level),
            Filter::Required => mark().is_some_and(|mark| mark.mark.as_deref() == Some("required")),
            Filter::Recommended => mark()
                .and_then(|mark| mark.mark.as_deref())
                .is_some_and(|mark| !mark.is_empty()),
            Filter::Group(group) => mark().is_some_and(|mark| mark.group == *group),
            Filter::Department(unit) => offering.unit_code.as_ref() == Some(unit),
            Filter::Language(wanted) => {
                let language = offering.instruction_language.as_str();
                language == *wanted || language == "ja-en"
            }
            Filter::Format(wanted) => offering.format.kinds.iter().any(|kind| kind == wanted),
            Filter::Kind(wanted) => offering.schedule.iter().any(|slot| slot.kind() == *wanted),
            Filter::Credits(credits) => offering.credits.total() == *credits,
            Filter::Free => !ctx.taken.contains(&offering.meta.id),
            Filter::Text(text) => self.haystack.contains(text),
        }
    }

    fn meets_all(&self, factors: &[Factor], ctx: &FinderContext) -> bool {
        factors.iter().all(|factor| {
            let mut alts = factor.alts.iter();
            if factor.r#type == "exclude" {
                alts.all(|excluded| !self.meets(excluded, ctx))
            } else {
                alts.any(|condition| self.meets(condition, ctx))
            }
        })
    }
}

/// A row that met every condition, with the either-or labels it met.
pub(crate) struct FinderMatch<'a> {
    pub course: &'a IndexedCourse,
    pub(crate) matched: Vec<String>,
}

/// A search over the courses it may list, with the conditions chosen so far.
pub(crate) struct Search<'a> {
    pub(crate) courses: Vec<&'a IndexedCourse>,
    pub(crate) keys: &'a [String],
    pub(crate) factors: &'a [Factor],
    pub(crate) ctx: &'a FinderContext,
}

impl<'a> Search<'a> {
    /// Every matching row, recommended first, then by code. `live` narrows
    /// them by the word being typed.
    pub(crate) fn matches(&self, live: &str) -> Vec<FinderMatch<'a>> {
        let ctx = self.ctx;
        let live = lower(live.trim());
        let mut seen = HashSet::new();
        let found = self.courses.iter().filter(|course| {
            course.haystack.contains(&live)
                && course.meets_all(self.factors, ctx)
                && seen.insert(&course.offering.meta.id)
        });
        let mut rows: Vec<_> = found
            .map(|course| FinderMatch {
                course,
                matched: self.either_or_labels(course),
            })
            .collect();
        let weight = |code: &str| mark_strength(recommendation(&ctx.recommended, code));
        rows.sort_by(|a, b| {
            let (a, b) = (&a.course.offering.code, &b.course.offering.code);
            weight(b).cmp(&weight(a)).then_with(|| a.cmp(b))
        });
        rows
    }

    fn either_or_labels(&self, course: &IndexedCourse) -> Vec<String> {
        let choices = self.factors.iter();
        let choices = choices.filter(|factor| factor.alts.len() > 1 && factor.r#type != "exclude");
        let met = choices
            .flat_map(|factor| &factor.alts)
            .filter(|condition| course.meets(condition, self.ctx));
        met.map(|condition| condition.label.clone()).collect()
    }

    /// How many rows there would be with `key` chosen too.
    fn count_with(&self, key: &str) -> i64 {
        let keys = [self.keys, &[key.to_owned()]].concat();
        let factors = factors_of(&keys, self.ctx).factors;
        let mut seen = HashSet::new();
        let courses = self.courses.iter();
        let found = courses.filter(|course| {
            course.meets_all(&factors, self.ctx) && seen.insert(&course.offering.meta.id)
        });
        found.count() as i64
    }

    /// What a typed word offers: categories, conditions with their counts,
    /// matching courses (as `row` presents them) and the word itself.
    pub(crate) fn suggest(
        &self,
        input: &str,
        row: impl Fn(&IndexedCourse) -> FinderRowView,
    ) -> Vec<Suggestion> {
        let excluding = input.starts_with('!');
        let typed = normalized(input.strip_prefix('!').unwrap_or(input));
        let typed = typed.trim();
        let mut out = Vec::new();

        if let Some(start) = level_filter(typed) {
            let codes = self.courses.iter().map(|course| &course.offering.code);
            let levels: BTreeSet<_> = codes.filter_map(|code| course_level(code)).collect();
            let levels = levels.iter().map(u64::to_string);
            for level in levels.filter(|level| level.starts_with(start)) {
                self.offer(&format!("{level}番台"), excluding, &mut out);
            }
            return out;
        }
        if typed.is_empty() {
            let usual: &[&str] = if excluding {
                &["集中", "特課研", "英語", "演習"]
            } else {
                &["推荐", "空き", "講義", "演習", "英語"]
            };
            for key in usual {
                self.offer(key, excluding, &mut out);
            }
            return out;
        }

        if !excluding && starts_level_filter(&typed.to_lowercase()) {
            out.push(Suggestion::Category {
                key: "level:".into(),
                label: "Course level".into(),
            });
        }
        for key in self.conditions_like(typed) {
            self.offer(&key, excluding, &mut out);
        }
        if !excluding {
            out.extend(self.courses_like(typed, row));
        }
        let key = with_exclusion(typed, excluding);
        if !self.keys.contains(&key) {
            // An exclusion says how many rows are left; a word's are on screen.
            let count = if key.starts_with('!') {
                self.count_with(&key)
            } else {
                -1
            };
            out.push(Suggestion::Text { key, count });
        }
        out
    }

    /// Adds the condition `key` names, unless it is chosen or offered already.
    fn offer(&self, key: &str, excluding: bool, out: &mut Vec<Suggestion>) {
        let key = with_exclusion(key, excluding);
        let offered = out.iter().any(
            |offer| matches!(offer, Suggestion::Condition { key: known, .. } if *known == key),
        );
        if offered || self.keys.contains(&key) {
            return;
        }
        let condition = condition(&key, self.ctx);
        let uncounted = ["dept", "code", "level", "text", "mark", "group"];
        let count = if !condition.exclude && uncounted.contains(&condition.r#type) {
            -1
        } else {
            self.count_with(&key)
        };
        out.push(Suggestion::Condition { key, condition, count });
    }

    /// The keys of the conditions `typed` may be the start of, the closest
    /// first.
    fn conditions_like(&self, typed: &str) -> Vec<String> {
        let typed_lower = typed.to_lowercase();
        let closeness = |alias: &String| {
            let alias = lower(alias);
            if alias == typed_lower {
                3
            } else if alias.starts_with(&typed_lower) {
                2
            } else if typed_lower.chars().count() >= 2 && alias.contains(&typed_lower) {
                1
            } else {
                0
            }
        };
        let mut found: Vec<(u8, String)> = Vec::new();
        for entry in vocabulary(self.ctx) {
            let names = std::iter::once(&entry.key).chain(&entry.aliases);
            let best = names.map(closeness).max().unwrap_or(0);
            if best > 0 {
                found.push((best, entry.key));
            }
        }
        found.sort_by_key(|(closeness, _)| Reverse(*closeness));

        let literal = condition(typed, self.ctx);
        let known = |(closeness, key): &(u8, String)| *key == literal.key || *closeness == 3;
        let mut keys = Vec::new();
        if !matches!(literal.r#type, "text" | "level") && !found.iter().any(known) {
            keys.push(literal.key);
        }
        keys.extend(found.into_iter().map(|(_, key)| key));
        keys.truncate(6);
        keys
    }

    /// The first few courses `typed` names.
    fn courses_like(
        &self,
        typed: &str,
        row: impl Fn(&IndexedCourse) -> FinderRowView,
    ) -> Vec<Suggestion> {
        let (upper, lower) = (typed.to_uppercase(), typed.to_lowercase());
        let chosen = factors_of(self.keys, self.ctx).factors;
        let mut seen = HashSet::new();
        let named = self.courses.iter().filter(|course| {
            let code = &course.offering.code;
            (code.starts_with(&upper) || course.haystack.contains(&lower)) && seen.insert(code)
        });
        let mut named: Vec<_> = named
            .map(|course| (course, !course.meets_all(&chosen, self.ctx)))
            .collect();
        // Courses that fit the chosen conditions first, then code matches.
        named
            .sort_by_key(|(course, outside)| (*outside, !course.offering.code.starts_with(&upper)));
        let named = named.into_iter().take(6);
        named
            .map(|(course, outside)| Suggestion::Course { row: row(course), outside })
            .collect()
    }
}

fn with_exclusion(key: &str, excluding: bool) -> String {
    if excluding {
        format!("!{key}")
    } else {
        key.to_owned()
    }
}
