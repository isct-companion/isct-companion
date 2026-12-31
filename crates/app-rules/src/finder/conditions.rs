//! What a typed word or a chosen pill means: the condition it names, and the
//! words a condition can be found by.
use crate::finder::contracts::TimeValue;
use crate::finder::FinderContext;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::LazyLock;
#[cfg(feature = "ts")]
use ts_rs::TS;
use unicode_normalization::UnicodeNormalization;

const DAYS: [&str; 6] = ["月", "火", "水", "木", "金", "土"];
const SHORT_DAYS: [&str; 6] = ["mon", "tue", "wed", "thu", "fri", "sat"];
const LONG_DAYS: [&str; 6] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];
const SLOTS: [(u8, u8); 5] = [(1, 2), (3, 4), (5, 6), (7, 8), (9, 10)];
const LEVEL_NAMES: [&str; 3] = ["level", "番台", "课程番台"];
/// The order the kinds of conditions show in.
const ORDER: [&str; 13] = [
    "dept", "level", "code", "time", "format", "lang", "kind", "credits", "mark", "group", "free",
    "text", "exclude",
];

macro_rules! captures {
    ($pattern:literal, $text:expr) => {{
        static RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new($pattern).ok());
        RE.as_ref().and_then(|regex| regex.captures($text))
    }};
}

pub(crate) fn normalized(value: &str) -> String {
    value.nfkc().collect()
}

pub(crate) fn lower(value: &str) -> String {
    normalized(value).to_lowercase()
}

/// What a condition asks of a course.
#[derive(Clone, Debug)]
pub(crate) enum Filter {
    /// Part of a teacher's name, in lower case.
    Teacher(String),
    Room(String),
    Time(TimeValue),
    Code(String),
    CodePrefix(String),
    /// `300` of `CSC.T372`.
    Level(u64),
    Recommended,
    Required,
    /// The study guide's group (`A群`).
    Group(String),
    /// A department's unit code.
    Department(String),
    Language(&'static str),
    Format(&'static str),
    /// A kind of schedule other than weekly.
    Kind(&'static str),
    Credits(f64),
    /// Clashes with nothing on the timetable.
    Free,
    /// Part of the code, the title or a teacher's name, in lower case.
    Text(String),
}

impl Filter {
    fn kind(&self) -> &'static str {
        match self {
            Self::Teacher(_) => "teacher",
            Self::Room(_) => "room",
            Self::Time(_) => "time",
            Self::Code(_) | Self::CodePrefix(_) => "code",
            Self::Level(_) => "level",
            Self::Recommended | Self::Required => "mark",
            Self::Group(_) => "group",
            Self::Department(_) => "dept",
            Self::Language(_) => "lang",
            Self::Format(_) => "format",
            Self::Kind(_) => "kind",
            Self::Credits(_) => "credits",
            Self::Free => "free",
            Self::Text(_) => "text",
        }
    }

    /// Its value as the shells read it.
    fn value(&self) -> Value {
        match self {
            Self::Teacher(text)
            | Self::Room(text)
            | Self::Code(text)
            | Self::CodePrefix(text)
            | Self::Group(text)
            | Self::Department(text)
            | Self::Text(text) => json!(text),
            Self::Language(name) | Self::Format(name) | Self::Kind(name) => json!(name),
            Self::Time(time) => json!(time),
            Self::Level(level) => json!(level),
            Self::Credits(credits) => json!(credits),
            Self::Recommended => json!("any"),
            Self::Required => json!("required"),
            Self::Free => json!(true),
        }
    }
}

// A condition of a search, as a pill shows it.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Condition {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub r#type: &'static str,
    // What names it in a request.
    pub key: String,
    pub label: String,
    #[cfg_attr(
        feature = "ts",
        ts(type = "(string | number | TimeValue | { id: string; value: string })[]")
    )]
    pub values: Vec<Value>,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub prefix: bool,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub exclude: bool,
    /// What `values` says to the shells, as the search goes by it.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub(crate) filter: Filter,
}

fn false_value(value: &bool) -> bool {
    !*value
}

impl Condition {
    fn new(filter: Filter, key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            r#type: filter.kind(),
            key: key.into(),
            label: label.into(),
            values: vec![filter.value()],
            prefix: matches!(filter, Filter::CodePrefix(_)),
            exclude: false,
            filter,
        }
    }

    /// One that shows as it is named.
    fn named(filter: Filter, key: String) -> Self {
        Self::new(filter, key.clone(), key)
    }
}

// Conditions of one kind: a course has to meet one of them.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Factor {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub r#type: &'static str,
    pub alts: Vec<Condition>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub(crate) struct Factors {
    pub factors: Vec<Factor>,
    pub duplicates: usize,
}

/// A word that names one condition, however it is written.
struct Word {
    aliases: &'static [&'static str],
    key: &'static str,
    label: &'static str,
    filter: Filter,
}

const WORDS: [Word; 10] = [
    Word {
        aliases: &["推荐", "推薦", "おすすめ", "rec", "recommended", "○"],
        key: "推荐",
        label: "Recommended",
        filter: Filter::Recommended,
    },
    Word {
        aliases: &["必修", "required", "◎"],
        key: "必修",
        label: "Required",
        filter: Filter::Required,
    },
    Word {
        aliases: &["空き", "free", "不冲突", "no-conflict"],
        key: "空き",
        label: "No conflict",
        filter: Filter::Free,
    },
    Word {
        aliases: &["講義", "lecture"],
        key: "講義",
        label: "講義",
        filter: Filter::Format("lecture"),
    },
    Word {
        aliases: &["演習", "exercise"],
        key: "演習",
        label: "演習",
        filter: Filter::Format("exercise"),
    },
    Word {
        aliases: &["実験", "実験等", "experiment"],
        key: "実験",
        label: "実験",
        filter: Filter::Format("experiment"),
    },
    Word {
        aliases: &["英語", "english"],
        key: "英語",
        label: "English-taught",
        filter: Filter::Language("en"),
    },
    Word {
        aliases: &["日本語", "japanese"],
        key: "日本語",
        label: "Japanese-taught",
        filter: Filter::Language("ja"),
    },
    Word {
        aliases: &["集中", "集中講義", "intensive"],
        key: "集中",
        label: "Intensive",
        filter: Filter::Kind("intensive"),
    },
    Word {
        aliases: &["特課研", "特課pj", "seminar"],
        key: "特課研",
        label: "Seminar",
        filter: Filter::Kind("seminar"),
    },
];

/// The condition a key or a typed word names; the word itself, looked for in
/// names and codes, when it names none.
pub(crate) fn condition(key: &str, ctx: &FinderContext) -> Condition {
    let excluded = key.strip_prefix('!').filter(|raw| !raw.is_empty());
    let raw = excluded.unwrap_or(key);
    let mut words = raw.split_whitespace();
    let first = words.next().unwrap_or_default();
    let second = words
        .next()
        .filter(|_| day_number(&lower(first)).is_some() || lower(first) == "group");
    let mut found = match second {
        Some(second) => recognize(first, Some(second), ctx),
        None => recognize(raw, None, ctx),
    };
    if excluded.is_some() {
        found.key = format!("!{}", found.key);
        found.exclude = true;
    }
    found
}

fn recognize(word: &str, next: Option<&str>, ctx: &FinderContext) -> Condition {
    let normalized = normalized(word);
    let typed = normalized.trim();
    let lower = typed.to_lowercase();
    labelled(typed)
        .or_else(|| course_code(typed))
        .or_else(|| class_time(typed, &lower, next))
        .or_else(|| course_level(typed, &lower))
        .or_else(|| known_word(&lower))
        .or_else(|| guide_group(typed, &lower, next))
        .or_else(|| credits(&lower))
        .or_else(|| department(&lower, ctx))
        .unwrap_or_else(|| Condition::new(Filter::Text(lower), typed, typed))
}

/// `teacher:Tanaka`, `教室:W9-324`.
fn labelled(typed: &str) -> Option<Condition> {
    let (label, value) = typed.split_once(':')?;
    let value = Some(value.trim()).filter(|value| !value.is_empty())?;
    let text = value.to_lowercase();
    let filter = match label.to_ascii_lowercase().as_str() {
        "teacher" | "instructor" | "教員" | "教师" => Filter::Teacher(text),
        "room" | "教室" => Filter::Room(text),
        _ => return None,
    };
    let key = format!("{}:{value}", filter.kind());
    Some(Condition::new(filter, key, format!("{label}: {value}")))
}

/// `CSC.T262`, or the start of one: `CSC.T2`, and `CSC` in capitals.
fn course_code(typed: &str) -> Option<Condition> {
    if let Some(code) = captures!(r"^([A-Za-z]{3}\.[A-Za-z][0-9]{3})(?:\.[A-Za-z])?$", typed) {
        let code = code.get(1)?.as_str().to_uppercase();
        return Some(Condition::named(Filter::Code(code.clone()), code));
    }
    captures!(r"^([A-Za-z]{3})(\.([A-Za-z][0-9]{0,2})?)?$", typed)?;
    if !typed.contains('.') {
        captures!(r"^[A-Z]{3}$", typed)?;
    }
    let prefix = typed.to_uppercase().trim_end_matches('.').to_owned();
    let start = if prefix.contains('.') {
        prefix.clone()
    } else {
        format!("{prefix}.")
    };
    let label = format!("{prefix}…");
    Some(Condition::new(Filter::CodePrefix(start), prefix, label))
}

/// `火3-4`, `tue 3-4`, `火曜` or `3-4限`.
fn class_time(typed: &str, lower: &str, next: Option<&str>) -> Option<Condition> {
    let number = |found: &regex::Captures<'_>, group: usize| {
        found.get(group).and_then(|text| text.as_str().parse().ok())
    };
    let day = |found: &regex::Captures<'_>| found.get(1).and_then(|day| day_number(day.as_str()));

    let with_periods =
        captures!(r"^([月火水木金土])(?:曜日?)?([0-9]{1,2})(?:-([0-9]{1,2}))?限?$", typed).or_else(
            || captures!(r"^(mon|tue|wed|thu|fri|sat)([0-9]{1,2})(?:-([0-9]{1,2}))?$", lower),
        );
    if let Some(found) = with_periods {
        return Some(time_condition(day(&found), number(&found, 2), number(&found, 3)));
    }
    let named = day_number(lower);
    let periods = next.and_then(|next| captures!(r"^([0-9]{1,2})(?:-([0-9]{1,2}))?$", next));
    if let (Some(_), Some(found)) = (named, periods) {
        return Some(time_condition(named, number(&found, 1), number(&found, 2)));
    }
    if let Some(found) = captures!(r"^([月火水木金土])曜日?$", typed) {
        return Some(time_condition(day(&found), None, None));
    }
    if named.is_some() && !DAYS.contains(&typed) {
        return Some(time_condition(named, None, None));
    }
    let found = captures!(r"^([0-9]{1,2})(?:-([0-9]{1,2}))?限$", typed)?;
    Some(time_condition(None, number(&found, 1), number(&found, 2)))
}

fn day_number(value: &str) -> Option<u8> {
    [SHORT_DAYS, LONG_DAYS, DAYS]
        .iter()
        .find_map(|names| names.iter().position(|day| *day == value))
        .map(|day| day as u8 + 1)
}

fn time_condition(day: Option<u8>, from: Option<u8>, to: Option<u8>) -> Condition {
    let (from, to) = match (from, to) {
        (Some(from), Some(to)) if to < from => (Some(to), Some(from)),
        (from, to) => (from, to.or(from)),
    };
    let name = day.and_then(|day| DAYS.get(usize::from(day.saturating_sub(1))));
    let name = name.copied().unwrap_or_default();
    let periods = match (from, to) {
        (Some(from), Some(to)) if from != to => format!("{from}-{to}"),
        (Some(from), _) => from.to_string(),
        (None, _) => String::new(),
    };
    let label = match (name, periods.as_str()) {
        (name, "") => format!("{name}曜"),
        ("", periods) => format!("{periods}限"),
        (name, periods) => format!("{name}{periods}"),
    };
    Condition::named(Filter::Time(TimeValue { day, from, to }), label)
}

/// `300番台`, `300-level` or `3xx`.
fn course_level(typed: &str, lower: &str) -> Option<Condition> {
    let found = captures!(r"^([1-9])00(?:番台|-level)$", typed)
        .or_else(|| captures!(r"^([1-9])xx$", lower))?;
    let level = found.get(1)?.as_str().parse::<u64>().ok()? * 100;
    Some(Condition::named(Filter::Level(level), format!("{level}番台")))
}

fn known_word(lower: &str) -> Option<Condition> {
    let mut words = WORDS.into_iter();
    let word = words.find(|word| word.aliases.contains(&lower))?;
    Some(Condition::new(word.filter, word.key, word.label))
}

/// `A群` or `group a`.
fn guide_group(typed: &str, lower: &str, next: Option<&str>) -> Option<Condition> {
    let found = captures!(r"^([A-Z])群$", typed).or_else(|| {
        let next = next.filter(|_| lower == "group")?;
        captures!(r"^([A-Za-z])$", next)
    })?;
    let group = found.get(1)?.as_str().to_uppercase();
    let name = format!("{group}群");
    Some(Condition::named(Filter::Group(group), name))
}

/// `2単位`, `1.5 credits`.
fn credits(lower: &str) -> Option<Condition> {
    let found = captures!(r"^([0-9](?:\.[0-9])?)(単位|cr|credits?)$", lower)?;
    let raw = found.get(1)?.as_str();
    let filter = Filter::Credits(raw.parse().unwrap_or(0.));
    Some(Condition::new(filter, format!("{raw}単位"), format!("{raw} cr")))
}

/// Keyed by its English id, shown by its name in the content language; a
/// Japanese or English name typed still finds it.
fn department(typed: &str, ctx: &FinderContext) -> Option<Condition> {
    let mut departments = ctx.departments.iter();
    let found = departments.find(|row| row.typed_names().any(|name| lower(name) == typed))?;
    let filter = Filter::Department(found.unit_code.clone());
    Some(Condition::new(filter, &found.id, &found.name))
}

/// The conditions `keys` name, those of one kind together; an exclusion and a
/// free word each stand alone.
pub(crate) fn factors_of(keys: &[String], ctx: &FinderContext) -> Factors {
    let mut result = Factors::default();
    for key in keys {
        let found = condition(key, ctx);
        let factors = &mut result.factors;
        if factors
            .iter()
            .flat_map(|factor| &factor.alts)
            .any(|known| known.key == found.key)
        {
            result.duplicates += 1;
            continue;
        }
        let kind = if found.exclude {
            "exclude"
        } else {
            found.r#type
        };
        let alone = matches!(kind, "text" | "exclude");
        let mut same = factors.iter_mut().filter(|_| !alone);
        match same.find(|factor| factor.r#type == kind) {
            Some(factor) => factor.alts.push(found),
            None => factors.push(Factor { r#type: kind, alts: vec![found] }),
        }
    }
    let place = |factor: &Factor| ORDER.iter().position(|kind| *kind == factor.r#type);
    result
        .factors
        .sort_by_key(|factor| place(factor).unwrap_or(ORDER.len()));
    result
}

/// What follows `level:` in a typed word.
pub(crate) fn level_filter(input: &str) -> Option<&str> {
    let (prefix, value) = input.split_once(':')?;
    LEVEL_NAMES
        .iter()
        .any(|alias| prefix.eq_ignore_ascii_case(alias))
        .then(|| value.trim())
}

/// Whether `typed`, in lower case, is the start of a name of the level filter.
pub(crate) fn starts_level_filter(typed: &str) -> bool {
    let mut names = LEVEL_NAMES.iter();
    names.any(|name| lower(name).starts_with(typed))
}

/// A condition's key and every word it can be found by while typing.
pub(crate) struct Entry {
    pub(crate) key: String,
    pub(crate) aliases: Vec<String>,
}

impl Entry {
    fn new<T: Into<String>>(key: impl Into<String>, aliases: impl IntoIterator<Item = T>) -> Self {
        Self {
            key: key.into(),
            aliases: aliases.into_iter().map(Into::into).collect(),
        }
    }
}

pub(crate) fn vocabulary(ctx: &FinderContext) -> Vec<Entry> {
    let mut out = Vec::new();
    for ((day, short), long) in DAYS.iter().zip(SHORT_DAYS).zip(LONG_DAYS) {
        let name = format!("{day}曜");
        out.push(Entry::new(&name, [day, name.as_str(), short, long]));
        for (a, b) in SLOTS {
            let key = format!("{day}{a}-{b}");
            let aliases = [
                key.clone(),
                format!("{day}{a}"),
                format!("{day}{b}"),
                format!("{short}{a}"),
                format!("{short} {a}"),
                format!("{short}{a}-{b}"),
            ];
            out.push(Entry::new(key, aliases));
        }
    }
    let recommended = ["推荐", "推薦", "おすすめ", "rec", "recommended"];
    out.push(Entry::new("推荐", recommended));
    out.push(Entry::new("必修", ["必修", "required"]));
    let groups = ctx.recommended.values().map(|marked| &marked.group);
    let groups: BTreeSet<_> = groups.filter(|group| !group.is_empty()).collect();
    for group in groups {
        let key = format!("{group}群");
        let aliases = [key.clone(), format!("group {}", group.to_lowercase())];
        out.push(Entry::new(key, aliases));
    }
    out.push(Entry::new("空き", ["空き", "free", "no conflict", "不冲突"]));
    for department in &ctx.departments {
        let names = department.typed_names().filter(|name| !name.is_empty());
        out.push(Entry::new(&department.id, names));
    }
    out.extend([
        Entry::new("講義", ["講義", "lecture"]),
        Entry::new("演習", ["演習", "exercise"]),
        Entry::new("実験", ["実験", "experiment"]),
        Entry::new("英語", ["英語", "english"]),
        Entry::new("日本語", ["日本語", "japanese"]),
        Entry::new("集中", ["集中", "集中講義", "intensive"]),
        Entry::new("特課研", ["特課研", "seminar"]),
    ]);
    out
}

/// The typed text that narrows the rows as it is typed, also while the
/// suggestions offer a condition it names (物理 narrows by text while 物理学系
/// is offered). None where text matching means nothing: an empty input, an
/// filter such as `level:`, an exclusion, or the syntax of a
/// condition itself (`火3-4`).
pub(crate) fn live_text(input: &str, ctx: &FinderContext) -> String {
    let value = input.trim();
    if value.is_empty()
        || level_filter(value).is_some()
        || value.starts_with('!')
        || condition(value, ctx).r#type != "text"
    {
        String::new()
    } else {
        value.into()
    }
}
