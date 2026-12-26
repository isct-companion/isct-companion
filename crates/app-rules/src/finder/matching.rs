use crate::finder::conditions::{
    condition, factors_of, level_filter, normalized, review_keys, vocabulary, Condition, Factor,
};
use crate::finder::contracts::{FinderRowView, Suggestion};
use crate::finder::personal::{mark_strength, overlap, recommendation, weekly};
use crate::finder::FinderContext;
use crate::reviews::BrowseTag;
use crate::rooms::Rooms;
use crate::schedule::course_rooms::{printed_room, slots};
use crate::schedule::credits::total_credits;
use crate::school::subjects::SubjectIndex;
use crate::text::locale::pick;
use crate::text::search::{has_words, rank, searchable, squeezed};
use crate::workspace::records::{array, text_or_empty as text};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashSet, sync::Arc};

/// A catalog row as the finder lists it, its names in the content language,
/// with the lowercase text of both languages a typed word is looked up in,
/// built once per catalog rather than per search.
pub(crate) struct IndexedCourse {
    pub course: Arc<Value>,
    pub(crate) haystack: String,
    /// Its code, as printed and without the dot, and its titles, by which
    /// matches are ranked (`rank`).
    pub(crate) names: Vec<String>,
    /// The subject its code belongs to.
    pub(crate) subject: Option<String>,
    teachers: Vec<String>,
    /// Its teachers' Japanese names, by which reviews name them.
    pub(crate) reviewed_as: Vec<String>,
    /// Every way to write its rooms (`Rooms::spellings`).
    rooms: Vec<String>,
}
impl IndexedCourse {
    pub(crate) fn new(mut course: Value, subjects: &SubjectIndex, rooms: &Rooms) -> Self {
        let language = rooms.language();
        let haystack = names_and_code(&course);
        let names = [
            text(&course, "code").to_owned(),
            undotted(text(&course, "code")),
        ]
        .into_iter()
        .chain(["ja", "en"].map(|lang| text(&course["title"], lang).to_owned()))
        .filter(|name| !name.is_empty())
        .map(|name| squeezed(&searchable(&name)))
        .collect();
        let teachers = array(&course, "instructors")
            .iter()
            .flat_map(|name| ["ja", "en"].map(|lang| searchable(text(name, lang))))
            .filter(|name| !name.is_empty())
            .collect();
        let reviewed_as = array(&course, "instructors")
            .iter()
            .map(|name| text(name, "ja").to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        let spellings = array(&course, "schedule")
            .iter()
            .filter_map(printed_room)
            .flat_map(|room| rooms.spellings(room))
            .collect();
        let title = pick(course.get("title"), language)
            .unwrap_or_default()
            .to_owned();
        course["title"] = title.into();
        let instructors: Vec<Value> = array(&course, "instructors")
            .iter()
            .filter_map(|name| pick(Some(name), language))
            .map(Value::from)
            .collect();
        course["instructors"] = instructors.into();
        course["schedule"] = Value::Array(
            slots(&course)
                .map(|(slot, raw)| {
                    let mut slot = slot.clone();
                    if !raw.is_empty() {
                        slot["room"] = rooms.label(&raw).into();
                    } else if let Some(row) = slot.as_object_mut() {
                        row.remove("room");
                    }
                    slot
                })
                .collect(),
        );
        Self {
            subject: subjects.offering(text(&course, "code")).map(str::to_owned),
            course: Arc::new(course),
            haystack,
            names,
            teachers,
            reviewed_as,
            rooms: spellings,
        }
    }
}
/// `MTH.T301` as it is typed in a hurry.
pub(crate) fn undotted(code: &str) -> String {
    code.replace('.', "")
}
fn names_and_code(course: &Value) -> String {
    let undotted = undotted(text(course, "code"));
    let mut terms = vec![
        text(course, "code"),
        &undotted,
        course
            .pointer("/title/ja")
            .and_then(Value::as_str)
            .unwrap_or(""),
        course
            .pointer("/title/en")
            .and_then(Value::as_str)
            .unwrap_or(""),
    ];
    for i in array(course, "instructors") {
        for lang in ["ja", "en"] {
            if let Some(v) = i.get(lang).and_then(Value::as_str) {
                terms.push(v);
            }
        }
    }
    searchable(
        &terms
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    )
}
fn course_level(course: &Value) -> Option<u64> {
    let (_, code) = text(course, "code").split_once('.')?;
    let digit = code.chars().nth(1)?.to_digit(10)?;
    (digit != 0).then_some(u64::from(digit) * 100)
}

fn hit(indexed: &IndexedCourse, c: &Condition, ctx: &FinderContext) -> bool {
    let course = &indexed.course;
    c.values.iter().any(|v| match c.r#type.as_str() {
        "teacher" => v
            .as_str()
            .is_some_and(|needle| indexed.teachers.iter().any(|name| name.contains(needle))),
        "room" => v
            .as_str()
            .map(crate::rooms::key)
            .is_some_and(|needle| indexed.rooms.iter().any(|room| room.contains(&needle))),
        "time" => weekly(course).any(|s| {
            (v.get("day").is_none() || v.get("day") == s.get("day"))
                && v.get("from").and_then(Value::as_u64).is_none_or(|from| {
                    overlap(s, from, v.get("to").and_then(Value::as_u64).unwrap_or(from))
                })
        }),
        "code" => v.as_str().is_some_and(|v| {
            if c.prefix {
                text(course, "code").starts_with(v)
            } else {
                text(course, "code") == v
            }
        }),
        "level" => course_level(course).is_some_and(|level| Some(level) == v.as_u64()),
        "mark" => recommendation(&ctx.recommended, text(course, "code")).is_some_and(|r| {
            if v == "required" {
                r.mark.as_deref() == Some("required")
            } else {
                r.mark.as_ref().is_some_and(|s| !s.is_empty())
            }
        }),
        "group" => recommendation(&ctx.recommended, text(course, "code"))
            .is_some_and(|r| Some(r.group.as_str()) == v.as_str()),
        "dept" => course.get("unitCode") == Some(v),
        "lang" => {
            course.get("instructionLanguage") == Some(v)
                || text(course, "instructionLanguage") == "ja-en"
        }
        "format" => course
            .get("format")
            .is_some_and(|format| array(format, "kinds").contains(v)),
        "kind" => array(course, "schedule")
            .iter()
            .any(|s| s.get("kind") == Some(v)),
        "credits" => v.as_f64() == Some(total_credits(course)),
        "free" => !ctx.taken.contains(text(course, "id")),
        "review" => ctx
            .reviews
            .as_ref()
            .zip(indexed.subject.as_ref())
            .zip(BrowseTag::deserialize(v).ok())
            .is_some_and(|((file, subject), tag)| file.said(subject, &indexed.reviewed_as, tag)),
        "text" => v
            .as_str()
            .is_some_and(|s| has_words(&[&indexed.haystack], s)),
        _ => false,
    })
}
fn matches(c: &IndexedCourse, factors: &[Factor], ctx: &FinderContext, live: &str) -> bool {
    has_words(&[&c.haystack], live)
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
        .filter(|c| matches(c, factors, ctx, "") && seen.insert(text(&c.course, "id")))
        .count()
}
/// A row that met every condition, with the either-or labels it met.
pub(crate) struct FinderMatch<'a> {
    pub course: &'a IndexedCourse,
    pub(crate) matched: Vec<String>,
}
/// Every matching row: the closest to the typed words first, then recommended
/// ones, then by code. `live` is `searchable`.
pub(crate) fn run<'a>(
    courses: &[&'a IndexedCourse],
    factors: &[Factor],
    ctx: &FinderContext,
    live: &str,
) -> Vec<FinderMatch<'a>> {
    let mut seen = HashSet::new();
    let mut rows: Vec<FinderMatch<'a>> = courses
        .iter()
        .filter(|c| matches(c, factors, ctx, live) && seen.insert(text(&c.course, "id")))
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
    let words = factors.iter().filter(|f| f.r#type == "text");
    let words = words.flat_map(|f| &f.alts).flat_map(|c| &c.values);
    let typed: Vec<&str> = words.filter_map(Value::as_str).chain([live]).collect();
    let typed = typed.join(" ");
    let weight = |c: &Value| mark_strength(recommendation(&ctx.recommended, text(c, "code")));
    rows.sort_by_cached_key(|row| {
        let course = &row.course.course;
        (
            rank(&row.course.names, &typed),
            std::cmp::Reverse(weight(course)),
            text(course, "code").to_owned(),
        )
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
            .filter_map(|course| course_level(&course.course))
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
            .any(|alias| searchable(alias).starts_with(&lt))
    {
        out.push(Suggestion::Category {
            key: "level:".into(),
            label: "Course level".into(),
        });
    }
    if typed.is_empty() {
        let common = if exclude {
            &["集中", "特課研", "英語", "演習"][..]
        } else {
            &["推荐", "空き", "講義", "演習", "英語"][..]
        };
        for key in common.iter().copied().chain(review_keys(ctx)) {
            add(key, &mut out);
        }
        return out;
    }
    let mut scored = Vec::new();
    for (key, aliases) in vocabulary(ctx) {
        let best = std::iter::once(&key)
            .chain(&aliases)
            .map(|v| {
                let la = searchable(v);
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
        let words = ctx.spelled(&lt);
        let chosen = factors_of(keys, ctx).factors;
        let mut seen = HashSet::new();
        let mut matching: Vec<_> = courses
            .iter()
            .filter(|c| has_words(&[&c.haystack], &words) && seen.insert(text(&c.course, "code")))
            .map(|c| (c, !matches(c, &chosen, ctx, "")))
            .collect();
        // Courses that fit the chosen conditions first, then the closest.
        matching.sort_by_cached_key(|(c, outside)| (*outside, rank(&c.names, &words)));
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
