use crate::finder::conditions::{
    condition, factors_of, level_filter, lower, normalized, vocabulary, Condition, Factor,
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
use std::{collections::HashSet, sync::Arc};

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

fn hit(indexed: &IndexedCourse, c: &Condition, ctx: &FinderContext) -> bool {
    let offering = &indexed.offering;
    let code = offering.code.as_str();
    c.values.iter().any(|v| match c.r#type.as_str() {
        "teacher" => v
            .as_str()
            .is_some_and(|needle| indexed.teachers.iter().any(|name| name.contains(needle))),
        "room" => v
            .as_str()
            .map(crate::rooms::key)
            .is_some_and(|needle| indexed.rooms.iter().any(|room| room.contains(&needle))),
        "time" => weekly(offering).any(|(day, (first, last))| {
            let number = |key: &str| v.get(key).and_then(Value::as_u64);
            (v.get("day").is_none() || number("day") == Some(u64::from(day)))
                && number("from").is_none_or(|from| {
                    let to = number("to").unwrap_or(from);
                    u64::from(first) <= to && from <= u64::from(last)
                })
        }),
        "code" => v.as_str().is_some_and(|v| {
            if c.prefix {
                code.starts_with(v)
            } else {
                code == v
            }
        }),
        "level" => course_level(code).is_some_and(|level| Some(level) == v.as_u64()),
        "mark" => recommendation(&ctx.recommended, code).is_some_and(|r| {
            if v == "required" {
                r.mark.as_deref() == Some("required")
            } else {
                r.mark.as_ref().is_some_and(|s| !s.is_empty())
            }
        }),
        "group" => recommendation(&ctx.recommended, code)
            .is_some_and(|r| Some(r.group.as_str()) == v.as_str()),
        "dept" => offering.unit_code.as_ref().is_some_and(|unit| v == unit),
        "lang" => {
            let language = offering.instruction_language.as_str();
            v == language || language == "ja-en"
        }
        "format" => offering.format.kinds.iter().any(|kind| v == kind),
        "kind" => offering.schedule.iter().any(|slot| v == slot.kind()),
        "credits" => v.as_f64() == Some(offering.credits.total()),
        "free" => !ctx.taken.contains(&offering.meta.id),
        "text" => v.as_str().is_some_and(|s| indexed.haystack.contains(s)),
        _ => false,
    })
}
fn matches(c: &IndexedCourse, factors: &[Factor], ctx: &FinderContext, live: &str) -> bool {
    (live.is_empty() || c.haystack.contains(live))
        && factors.iter().all(|f| {
            if f.r#type == "exclude" {
                f.alts.first().is_none_or(|a| !hit(c, a, ctx))
            } else {
                f.alts.iter().any(|a| hit(c, a, ctx))
            }
        })
}
/// How many rows [`run`] would return, without building them.
fn count_rows(courses: &[&IndexedCourse], factors: &[Factor], ctx: &FinderContext) -> usize {
    let mut seen = HashSet::new();
    courses
        .iter()
        .filter(|c| matches(c, factors, ctx, "") && seen.insert(&c.offering.meta.id))
        .count()
}
/// A row that met every condition, with the either-or labels it met.
pub(crate) struct FinderMatch<'a> {
    pub course: &'a IndexedCourse,
    pub(crate) matched: Vec<String>,
}
/// Every matching row, recommended first, then by code.
pub(crate) fn run<'a>(
    courses: &[&'a IndexedCourse],
    factors: &[Factor],
    ctx: &FinderContext,
    live: &str,
) -> Vec<FinderMatch<'a>> {
    let live = lower(live.trim());
    let mut seen = HashSet::new();
    let mut rows: Vec<FinderMatch<'a>> = courses
        .iter()
        .filter(|c| matches(c, factors, ctx, &live) && seen.insert(&c.offering.meta.id))
        .map(|c| FinderMatch {
            course: c,
            matched: factors
                .iter()
                .filter(|f| f.alts.len() > 1 && f.r#type != "exclude")
                .flat_map(|f| {
                    f.alts
                        .iter()
                        .filter(|a| hit(c, a, ctx))
                        .map(|a| a.label.clone())
                })
                .collect::<Vec<_>>(),
        })
        .collect();
    let code = |found: &FinderMatch<'a>| found.course.offering.code.as_str();
    let weight = |code: &str| mark_strength(recommendation(&ctx.recommended, code));
    rows.sort_by(|a, b| {
        let (a, b) = (code(a), code(b));
        weight(b).cmp(&weight(a)).then_with(|| a.cmp(b))
    });
    rows
}

/// What a typed word offers: categories, conditions with their counts,
/// matching courses (as `row` presents them) and the word itself.
pub(crate) fn suggest(
    input: &str,
    keys: &[String],
    courses: &[&IndexedCourse],
    ctx: &FinderContext,
    row: &dyn Fn(&IndexedCourse) -> FinderRowView,
) -> Vec<Suggestion> {
    let exclude = input.starts_with('!');
    let typed = normalized(if exclude {
        input.strip_prefix('!').unwrap_or(input)
    } else {
        input
    });
    let typed = typed.trim();
    let lt = typed.to_lowercase();
    let mut out = Vec::new();
    let count = |key: &str| {
        let mut keys = keys.to_vec();
        keys.push(key.into());
        count_rows(courses, &factors_of(&keys, ctx).factors, ctx)
    };
    let add = |key: &str, out: &mut Vec<Suggestion>| {
        let full = if exclude {
            format!("!{key}")
        } else {
            key.into()
        };
        if keys.contains(&full)
            || out
                .iter()
                .any(|v| matches!(v, Suggestion::Condition { key, .. } if key == &full))
        {
            return;
        }
        let c = condition(&full, ctx);
        let without_count = !c.exclude
            && ["dept", "code", "level", "text", "mark", "group"].contains(&c.r#type.as_str());
        out.push(Suggestion::Condition {
            count: if without_count {
                -1
            } else {
                count(&full) as i64
            },
            key: full,
            condition: c,
        });
    };
    if let Some(prefix) = level_filter(typed) {
        let levels = courses
            .iter()
            .filter_map(|course| course_level(&course.offering.code))
            .collect::<std::collections::BTreeSet<_>>();
        for level in levels
            .into_iter()
            .filter(|level| level.to_string().starts_with(prefix))
        {
            add(&format!("{level}番台"), &mut out);
        }
        return out;
    }
    if !exclude
        && !typed.is_empty()
        && ["level", "番台", "课程番台"]
            .iter()
            .any(|alias| lower(alias).starts_with(&lt))
    {
        out.push(Suggestion::Category {
            key: "level:".into(),
            label: "Course level".into(),
        });
    }
    if typed.is_empty() {
        for key in if exclude {
            &["集中", "特課研", "英語", "演習"][..]
        } else {
            &["推荐", "空き", "講義", "演習", "英語"][..]
        } {
            add(key, &mut out);
        }
        return out;
    }
    let mut scored = Vec::new();
    for (key, aliases) in vocabulary(ctx) {
        let best = std::iter::once(&key)
            .chain(&aliases)
            .map(|v| {
                let la = lower(v);
                if la == lt {
                    3
                } else if la.starts_with(&lt) {
                    2
                } else if lt.chars().count() >= 2 && la.contains(&lt) {
                    1
                } else {
                    0
                }
            })
            .max()
            .unwrap_or(0);
        if best > 0 {
            scored.push((best, key));
        }
    }
    scored.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    let literal = condition(typed, ctx);
    if literal.r#type != "text"
        && literal.r#type != "level"
        && !scored
            .iter()
            .any(|(score, key)| *key == literal.key || *score == 3)
    {
        scored.insert(0, (4, literal.key));
    }
    for (_, key) in scored.iter().take(6) {
        add(key, &mut out);
    }
    if !exclude {
        let upper = typed.to_uppercase();
        let chosen = factors_of(keys, ctx).factors;
        let mut seen = HashSet::new();
        let mut matching: Vec<_> = courses
            .iter()
            .filter(|c| {
                (c.offering.code.starts_with(&upper) || c.haystack.contains(&lt))
                    && seen.insert(&c.offering.code)
            })
            .map(|c| (c, !matches(c, &chosen, ctx, "")))
            .collect();
        // Courses that fit the chosen conditions first, then code matches.
        matching.sort_by_key(|(c, outside)| (*outside, !c.offering.code.starts_with(&upper)));
        for (c, outside) in matching.into_iter().take(6) {
            out.push(Suggestion::Course { row: row(c), outside });
        }
    }
    let key = if exclude {
        format!("!{typed}")
    } else {
        typed.into()
    };
    if !keys.contains(&key) {
        out.push(Suggestion::Text {
            count: if key.starts_with('!') {
                count(&key) as i64
            } else {
                -1
            },
            key,
        });
    }
    out
}
