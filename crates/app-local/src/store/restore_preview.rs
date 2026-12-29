//! What a restore changes, item by item in the things a person knows: a
//! course is one however many records describe it, and a record that shows
//! nothing (an assignment neither hidden nor pinned) is none.
use super::*;
use app_rules::rooms::Rooms;
use app_rules::schedule::exams::recorded_exam;
use app_rules::schedule::occurrence::{key_date, session_with, OccurrenceKind};
use app_rules::text::locale::pick;
use app_rules::text::merge::lf;
use app_rules::workspace::backup::USER_BACKUP_TABLES;
use app_rules::workspace::colors::is_hex_color;
use app_rules::workspace::contracts::ScheduleChange;
use app_rules::workspace::records::{content_value, string_field};
use app_rules::workspace::rows;
use app_rules::workspace::settings::SYNCED_PREFERENCES;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What sort of thing an item is; its words are `key`'s.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum RestoreKind {
    Courses,
    Plans,
    Events,
    Timetable,
    Calendar,
    Assignments,
    Study,
    Settings,
}

impl RestoreKind {
    fn key(self) -> &'static str {
        match self {
            Self::Courses => "restorePreview.kind.courses",
            Self::Plans => "restorePreview.kind.plans",
            Self::Events => "restorePreview.kind.events",
            Self::Timetable => "restorePreview.kind.timetable",
            Self::Calendar => "restorePreview.kind.calendar",
            Self::Assignments => "restorePreview.kind.assignments",
            Self::Study => "restorePreview.kind.study",
            Self::Settings => "restorePreview.kind.settings",
        }
    }
}

/// A name or value to show; shells translate and format, Core picks.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RestoreText {
    /// As the person or the school wrote it.
    Text { text: String },
    /// An i18n key.
    Label { key: String },
    /// A civil date, `YYYY-MM-DD`.
    Date { date: String },
    /// `#rrggbb`, shown as a swatch.
    Color { color: String },
}

/// One part of an item that differs, each side as words shown side by side.
/// With neither only the fact is shown: the value is no short text (a style
/// sheet).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RestoreField {
    /// None on an item that says it all itself, such as the theme or what a
    /// day's class becomes.
    pub name: Option<RestoreText>,
    pub before: Vec<RestoreText>,
    pub after: Vec<RestoreText>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RestoreItem {
    /// What sort of thing it is: a course, a class day, a setting.
    pub category: RestoreText,
    pub name: RestoreText,
    /// Which one of that name: its quarter, date or course.
    pub detail: Option<RestoreText>,
    /// What differs; empty on an item that comes back or goes.
    pub fields: Vec<RestoreField>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum RestoreEffect {
    /// Deleted since, and back after the restore.
    Returned,
    Changed,
    /// Added since, and gone after the restore.
    Removed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RestoreSection {
    pub effect: RestoreEffect,
    pub title: RestoreText,
    pub items: Vec<RestoreItem>,
}

/// No sections: the version holds what this device shows now.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RestoreChanges {
    /// Those with items, in the order returned, changed, removed.
    pub sections: Vec<RestoreSection>,
}

/// One thing as it shows. `exists` when the person made it, so it can come
/// and go; `fields` by label, each with the stored value to compare.
struct Thing {
    exists: bool,
    name: RestoreText,
    detail: Option<RestoreText>,
    fields: Fields,
    /// What a part reads without the person's record, by label: the school's
    /// course name, the day as the timetable has it.
    defaults: Defaults,
}
type Defaults = BTreeMap<Option<String>, Vec<RestoreText>>;
/// The stored data, compared, and what to show of it. Only the data decides
/// whether a part changed; the words only show it, and may leave out what
/// they cannot say.
type Part = (Value, Vec<RestoreText>);
type Fields = BTreeMap<Option<String>, Part>;
pub(super) struct Things(BTreeMap<(RestoreKind, String), Thing>);

fn text(text: impl Into<String>) -> RestoreText {
    RestoreText::Text { text: text.into() }
}
fn label(key: impl Into<String>) -> RestoreText {
    RestoreText::Label { key: key.into() }
}
fn date(date: impl Into<String>) -> RestoreText {
    RestoreText::Date { date: date.into() }
}
fn field(name: &str) -> String {
    format!("restorePreview.field.{name}")
}
fn color(value: &Value) -> Option<RestoreText> {
    value
        .as_str()
        .filter(|color| is_hex_color(color))
        .map(|color| RestoreText::Color { color: color.into() })
}
fn switch(on: bool) -> RestoreText {
    label(if on {
        "settings.extensions.on"
    } else {
        "settings.main.off"
    })
}

/// Course names by id, with the quarter each is taught in.
struct Names<'a> {
    rooms: &'a Rooms,
    workspace: &'a Value,
    courses: BTreeMap<String, (String, Option<String>)>,
    /// Each course as it reads without the person's changes to it.
    defaults: BTreeMap<String, Defaults>,
    /// Offerings a plan names, from the catalogue descriptions kept with it.
    offerings: BTreeMap<String, String>,
}

impl<'a> Names<'a> {
    fn read(
        connection: &Connection,
        workspace: &'a Value,
        rooms: &'a Rooms,
    ) -> Result<Self, DataError> {
        let language = rooms.language();
        let mut names = Self {
            rooms,
            workspace,
            courses: BTreeMap::new(),
            defaults: BTreeMap::new(),
            offerings: BTreeMap::new(),
        };
        let mut statement =
            connection.prepare("SELECT value FROM merged_rows WHERE kind='course'")?;
        let merged = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let merged = merged
            .iter()
            .filter_map(|raw| serde_json::from_str::<Value>(raw).ok());
        // The person's own course over the merged one it is part of, which
        // is not merged again before a preview rolls back.
        for course in merged.chain(read_rows(connection, "manual_courses")?) {
            let Some(id) = course["id"].as_str() else {
                continue;
            };
            let Some(title) = pick(course.pointer("/names/title"), language)
                .or_else(|| course["title"].as_str())
                .filter(|title| !title.is_empty())
            else {
                continue;
            };
            if let Some(offering) = course["offeringId"].as_str() {
                names.offerings.insert(offering.into(), title.into());
            }
            let term = course["termId"].as_str().map(str::to_owned);
            let instructor = pick(course.pointer("/names/instructor"), language)
                .or_else(|| course["instructor"].as_str());
            let defaults = [
                ("title", Some(text(title))),
                ("instructor", instructor.map(text)),
                ("color", color(&course["color"])),
            ];
            names.defaults.insert(
                id.into(),
                defaults
                    .into_iter()
                    .filter_map(|(name, shown)| Some((Some(field(name)), vec![shown?])))
                    .collect(),
            );
            names.courses.insert(id.into(), (title.into(), term));
        }
        Ok(names)
    }

    fn course(&self, id: &str) -> (RestoreText, Option<RestoreText>) {
        self.courses.get(id).map_or_else(
            || (label("restorePreview.unknownCourse"), None),
            |(title, term)| (text(title), term.clone().map(text)),
        )
    }

    /// A course's name, by id.
    fn title(&self, id: Option<&str>) -> Option<String> {
        self.courses.get(id?).map(|(title, _)| title.clone())
    }

    /// The course a class session's key starts with.
    fn session(&self, key: &str) -> Option<RestoreText> {
        self.courses
            .iter()
            .filter(|(id, _)| {
                key.strip_prefix(id.as_str())
                    .is_some_and(|rest| rest.starts_with('-'))
            })
            .max_by_key(|(id, _)| id.len())
            .map(|(_, (title, _))| text(title))
    }
}

pub(super) fn shown(
    connection: &Connection,
    workspace: &Value,
    rooms: &Rooms,
) -> Result<Things, DataError> {
    let names = Names::read(connection, workspace, rooms)?;
    let mut things = Things(BTreeMap::new());
    for table in USER_BACKUP_TABLES {
        let rows = read_rows(connection, table)?;
        // Aliases can leave several rows for one target; the view shows one.
        let rows = match *table {
            "course_overrides" | "assignment_marks" | "schedule_overrides" => {
                app_rules::merge::overlays::winners_by_target(table, rows)?
                    .into_iter()
                    .collect::<Vec<_>>()
            }
            _ => rows
                .into_iter()
                .map(|row| Ok((string_field(&row, "id")?.to_owned(), row)))
                .collect::<Result<_, DataError>>()?,
        };
        for (key, row) in rows {
            if !row.get("deletedAt").is_some_and(Value::is_string) {
                things.record(connection, &names, table, key, &row)?;
            }
        }
    }
    things.settings(connection)?;
    Ok(things)
}

impl Things {
    fn record(
        &mut self,
        connection: &Connection,
        names: &Names<'_>,
        table: &str,
        key: String,
        row: &Value,
    ) -> Result<(), DataError> {
        let course_id = row["courseId"].as_str().unwrap_or(&key).to_owned();
        let (kind, key, exists, (name, detail)) = match table {
            // A saved catalogue description belongs to its plan.
            "manual_courses" if row["source"]["provider"] == "kyomu" => return Ok(()),
            "manual_courses" => {
                let name = names.course(&key);
                (RestoreKind::Courses, key, true, name)
            }
            "manual_memberships" | "course_overrides" => {
                let name = names.course(&course_id);
                (RestoreKind::Courses, course_id, false, name)
            }
            "plan_items" => {
                let term = row["termId"].as_str().map(text);
                let offering = row["offeringId"].as_str();
                let name = names
                    .courses
                    .get(&course_id)
                    .map(|(title, _)| title)
                    .or_else(|| names.offerings.get(offering?))
                    .map_or_else(
                        || offering.map_or_else(|| label("restorePreview.unknownCourse"), text),
                        text,
                    );
                (RestoreKind::Plans, key, true, (name, term))
            }
            "personal_events" => {
                let name = text(row["title"].as_str().unwrap_or_default());
                let term = row["termId"].as_str().map(text);
                (RestoreKind::Events, key, true, (name, term))
            }
            "calendar_exceptions" => {
                let name = date(row["date"].as_str().unwrap_or_default());
                let about = row["label"].as_str().filter(|label| !label.is_empty());
                (RestoreKind::Calendar, key, true, (name, about.map(text)))
            }
            "assignment_marks" => {
                let name = assignment(connection, names, &key)?;
                (RestoreKind::Assignments, key, false, name)
            }
            "subscriptions" => {
                let name = match row["kind"].as_str().unwrap_or_default() {
                    "calendar" => "settings.academicCalendar.academicCalendar",
                    "departments" => "settings.main.department",
                    "important-dates" => "today.importantDates",
                    "exams" => "settings.dataUpdates.examTimetable",
                    "class-schedules" => "settings.dataUpdates.alternatingClassSchedules",
                    _ => "settings.dataUpdates.officialData",
                };
                (RestoreKind::Settings, key, false, (label(name), None))
            }
            "intensive_schedules" => {
                let name = names.course(&course_id);
                (RestoreKind::Timetable, key, false, name)
            }
            // A change to one class, named by its course and the day it was
            // published on (slotledger `ftq4h5`).
            "session_records" => {
                let (name, _) = names.course(&course_id);
                let day = row["target"]["slot"]["date"].as_str().map(date);
                (RestoreKind::Timetable, key, false, (name, day))
            }
            _ => {
                // A change to a class added since or before says nothing on
                // the side that has no such class.
                let thing = (RestoreKind::Timetable, key);
                if !thing.1.contains(EXTRA) || self.0.contains_key(&thing) {
                    let session = session(names, &thing.1, Some(row));
                    self.0.insert(thing, session);
                }
                return Ok(());
            }
        };
        if table == "course_overrides" {
            // A class the person added is that day's class, as any other.
            for day in row["extraClasses"].as_array().into_iter().flatten() {
                let key = format!("{key}{EXTRA}{}", day.as_str().unwrap_or_default());
                let session = session(names, &key, None);
                self.0.insert((RestoreKind::Timetable, key), session);
            }
        }
        let fields = fields(table, row);
        if fields.is_empty() && !exists {
            return Ok(());
        }
        let defaults = match table {
            "manual_courses" | "course_overrides" | "manual_memberships" => {
                names.defaults.get(&key).cloned().unwrap_or_default()
            }
            "assignment_marks" => Defaults::from([(None, vec![label("restorePreview.unmarked")])]),
            "subscriptions" => Defaults::from([(None, vec![switch(true)])]),
            _ => Defaults::new(),
        };
        let thing = self.0.entry((kind, key)).or_insert(Thing {
            exists,
            name,
            detail,
            fields: BTreeMap::new(),
            defaults,
        });
        thing.exists |= exists;
        thing.fields.extend(fields);
        Ok(())
    }

    fn settings(&mut self, connection: &Connection) -> Result<(), DataError> {
        let stored = read_settings_export(connection)?;
        let value = |key: &str| {
            stored
                .iter()
                .find(|row| row["key"] == key && !row["deletedAt"].is_string())
                .map(|row| row["value"].clone())
                .filter(|value| !value.is_null())
        };
        let defaults = empty_workspace();
        for (key, pointer) in SYNCED_PREFERENCES {
            let value = value(key)
                .or_else(|| defaults["settings"].pointer(pointer).cloned())
                .unwrap_or_default();
            let (name, detail, field, shown) = preference(key, &value);
            // A page style is compared as its merge reads it (`merge::lf`):
            // any other difference, a comment too, can decide which lines
            // the app's later look replaces.
            let value = match key.starts_with("preference.siteStyle.") {
                true => {
                    let text = |part: &str| lf(value[part].as_str().unwrap_or_default());
                    json!({"text": text("text"), "base": text("base")})
                }
                false => value,
            };
            self.0.insert(
                (RestoreKind::Settings, (*key).into()),
                Thing {
                    exists: false,
                    name: label(name),
                    detail: detail.map(label),
                    fields: BTreeMap::from([(
                        field.map(str::to_owned),
                        (value, shown.into_iter().collect()),
                    )]),
                    defaults: Defaults::new(),
                },
            );
        }
        for (key, name) in [
            ("academicProfile", "settings.main.studyProfile"),
            ("terms", "settings.academicCalendar.quarters"),
            ("classGroups", "restorePreview.classGroups"),
        ] {
            let value = value(key).unwrap_or_default();
            let mut fields = BTreeMap::new();
            if key == "academicProfile" {
                let mut rest = value.clone();
                let year = rest
                    .as_object_mut()
                    .and_then(|profile| profile.remove("admissionYear"))
                    .unwrap_or_default();
                let shown = year.as_i64().map(|year| text(year.to_string()));
                fields.insert(
                    Some("settings.main.admissionYear".into()),
                    (year, shown.into_iter().collect()),
                );
                fields.insert(Some(field("other")), (rest, Vec::new()));
            } else {
                fields.insert(None, (value, Vec::new()));
            }
            self.0.insert(
                (RestoreKind::Study, key.into()),
                Thing {
                    exists: false,
                    name: label(name),
                    detail: None,
                    fields,
                    defaults: Defaults::new(),
                },
            );
        }
        Ok(())
    }
}

/// In the key of a class the person added to a course.
const EXTRA: &str = "-extra-";

/// A day of a class or exam as the timetable makes it, to show.
struct Day {
    date: String,
    start: String,
    end: String,
    room: String,
    title: String,
    course: Option<String>,
    cancelled: bool,
    /// `class`, `exam` or `quiz`.
    kind: &'static str,
}
/// A day held, or the label of what there is instead: no class, hidden.
type Held = Result<Day, &'static str>;

/// The day of a class or exam with the person's `change` to it, against the
/// day without it.
fn session(names: &Names<'_>, key: &str, change: Option<&Value>) -> Thing {
    let day = key_date(key);
    // A change no rule can read leaves the day as it is without one.
    let read = change.and_then(|row| rows::read::<ScheduleChange>(row).ok());
    let recorded = read.as_ref().filter(|change| change.base.is_some());
    let held = |change: Option<&ScheduleChange>| match recorded {
        Some(record) => exam(names, record, change),
        None => class(names, key, change),
    };
    let base = if key.contains(EXTRA) {
        Err("restorePreview.noClass")
    } else {
        held(None)
    };
    // The record itself, but for which day it names: one day can be named
    // in more than one way. A class the person added and changed nothing of
    // is there all the same.
    let value = change.map_or_else(
        || json!("added"),
        |change| {
            let mut value = content_value(change);
            if let Some(value) = value.as_object_mut() {
                for key in ["id", "targetKey", "targetKind", "sourceKey"] {
                    value.remove(key);
                }
            }
            value
        },
    );
    Thing {
        exists: false,
        name: names
            .session(key)
            .or_else(|| Some(text(&recorded?.base.as_ref()?.title)))
            .unwrap_or_else(|| label("restorePreview.unknownCourse")),
        detail: recorded
            .and_then(|record| Some(record.base.as_ref()?.date.as_str()))
            .or(day)
            .map(date),
        fields: BTreeMap::from([(None, (value, reading(&held(read.as_ref()), &base, day)))]),
        defaults: BTreeMap::from([(None, reading(&base, &base, day))]),
    }
}

/// A class session as the timetable holds it with `change`.
fn class(names: &Names<'_>, key: &str, change: Option<&ScheduleChange>) -> Held {
    if change.is_some_and(|change| change.hidden) {
        return Err("restorePreview.noClass");
    }
    let Ok(Some(session)) = session_with(names.workspace, names.rooms, key, change) else {
        return Err("restorePreview.class");
    };
    let kind = match (session.kind, session.quiz) {
        (OccurrenceKind::Exam, Some(true)) => "quiz",
        (OccurrenceKind::Exam, _) => "exam",
        _ => "class",
    };
    Ok(Day {
        date: session.date,
        start: session.start_time,
        end: session.end_time,
        room: session.room_label,
        title: session.title,
        course: names.title(session.course_id.as_deref()),
        cancelled: session.cancelled == Some(true),
        kind,
    })
}

/// A published exam as its correction recorded it, with the correction
/// `change` when there is one.
fn exam(names: &Names<'_>, record: &ScheduleChange, change: Option<&ScheduleChange>) -> Held {
    if change.is_some_and(|change| change.hidden) {
        return Err("assignments.hidden");
    }
    let Some(view) = recorded_exam(names.workspace, names.rooms, record, change.is_some()) else {
        return Err("restorePreview.class");
    };
    let kind = match view.kind.as_str() {
        "quiz" => "quiz",
        "class" => "class",
        _ => "exam",
    };
    Ok(Day {
        date: view.date,
        start: view.start_time.unwrap_or_default(),
        end: view.end_time.unwrap_or_default(),
        room: view.room_label,
        title: view.title,
        course: names.title(view.course_id.as_deref()),
        cancelled: view.status == "cancelled",
        kind,
    })
}

/// What a day reads: cancelled, or its hours and room, with what else sets
/// it apart from the day without the person's change (`base`).
fn reading(held: &Held, base: &Held, day: Option<&str>) -> Vec<RestoreText> {
    let held = match held {
        Err(instead) => return vec![label(*instead)],
        Ok(held) if held.cancelled => return vec![label("lessonDates.cancelled")],
        Ok(held) => held,
    };
    let base = base.as_ref().ok();
    let apart = |part: fn(&Day) -> &str| base.is_some_and(|base| part(base) != part(held));
    let kind = (held.kind != base.map_or("class", |base| base.kind)).then(|| {
        label(match held.kind {
            "exam" => "lessonDates.exam",
            "quiz" => "lessonDates.quiz",
            _ => "restorePreview.class",
        })
    });
    let reference = base.map(|base| base.date.as_str()).or(day);
    let moved = (reference != Some(held.date.as_str())).then(|| date(&held.date));
    let hours = (!held.start.is_empty()).then(|| text(format!("{}–{}", held.start, held.end)));
    let room = (!held.room.is_empty()).then(|| text(&held.room));
    let title = apart(|day| &day.title).then(|| text(&held.title));
    let course = base
        .is_some_and(|base| base.course != held.course)
        .then(|| held.course.as_deref().map(text))
        .flatten();
    [kind, moved, hours, room, title, course]
        .into_iter()
        .flatten()
        .collect()
}

/// The marked assignment's title and course.
fn assignment(
    connection: &Connection,
    names: &Names<'_>,
    source_key: &str,
) -> Result<(RestoreText, Option<RestoreText>), DataError> {
    let stored: Option<String> = connection
        .query_row(
            "SELECT value FROM assignments WHERE json_extract(value,'$.sourceKey')=?1",
            [source_key],
            |row| row.get(0),
        )
        .optional()?;
    let Some(assignment) = stored.and_then(|raw| serde_json::from_str::<Value>(&raw).ok()) else {
        return Ok((label("restorePreview.unknownAssignment"), None));
    };
    let course = assignment["courseId"]
        .as_str()
        .and_then(|id| names.courses.get(id))
        .map(|(title, _)| text(title));
    let title = assignment["title"].as_str().unwrap_or_default();
    Ok((text(title), course))
}

/// The parts of a record that show, by label. Parts of no label of their own
/// are one "other", so nothing that differs goes unmentioned.
fn fields(table: &str, row: &Value) -> Fields {
    let on = |key: &str| !matches!(row[key], Value::Null | Value::Bool(false));
    let mut fields = Fields::new();
    match table {
        // A missing row has the switch on; its `url` is never read.
        "subscriptions" => {
            if row["enabled"] == false {
                fields.insert(None, (json!(false), vec![switch(false)]));
            }
            return fields;
        }
        "assignment_marks" => {
            let shown = [
                ("hidden", "assignments.hidden"),
                ("pinned", "restorePreview.pinned"),
                ("completedAt", "restorePreview.completed"),
            ]
            .into_iter()
            .filter(|(key, _)| on(key))
            .map(|(_, name)| label(name))
            .collect::<Vec<_>>();
            return (!shown.is_empty())
                .then(|| (None, (json!(shown), shown)))
                .into_iter()
                .collect();
        }
        _ => {}
    }
    let (mut groups, mut other) = (BTreeMap::<&str, Map<String, Value>>::new(), Map::new());
    let content = content_value(row);
    for (key, value) in content.as_object().into_iter().flatten() {
        let empty = matches!(value, Value::Null | Value::Bool(false))
            || value == &json!("")
            || value == &json!([])
            || value == &json!({});
        if empty {
            continue;
        }
        // Parts the merge keeps together are one here too. A course's
        // meetings and lesson record are when it takes place as well.
        let group = app_rules::workspace::fields::group(table, key).or(match key.as_str() {
            "meetings" | "lessonLog" => Some("when"),
            _ => None,
        });
        if let Some(group) = group {
            groups
                .entry(group)
                .or_default()
                .insert(key.clone(), value.clone());
            continue;
        }
        let (name, shown) = match key.as_str() {
            // What the record is of, not what it says; a course's added
            // classes are days of their own (`session`).
            "id" | "source" | "sourceKey" | "courseId" | "kind" | "termId" | "offeringId"
            | "evidence" | "names" | "extraClasses" => continue,
            "color" => (Some(field("color")), color(value)),
            "state" if value == "planned" => (None, Some(label("timetable.planned"))),
            "state" => (None, Some(label("restorePreview.candidate"))),
            "title" | "instructor" | "room" | "label" => {
                (Some(field(key)), value.as_str().map(text))
            }
            // The person's rooms for a school course's classes, each named
            // once however many classes it holds.
            "rooms" => {
                let rooms: BTreeSet<_> = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|slot| slot["room"].as_str())
                    .collect();
                let rooms = rooms.into_iter().collect::<Vec<_>>().join(", ");
                (Some(field("room")), Some(text(&rooms)))
            }
            _ => {
                other.insert(key.clone(), value.clone());
                continue;
            }
        };
        fields.insert(name, (value.clone(), shown.into_iter().collect()));
    }
    for (group, parts) in groups {
        let shown = match group {
            "when" => {
                let days = row["days"].as_array().into_iter().flatten();
                let days = days
                    .filter_map(Value::as_u64)
                    .filter(|day| (1..=7).contains(day))
                    .map(|day| label(format!("restorePreview.weekday.{day}")));
                let hours = row["startTime"]
                    .as_str()
                    .zip(row["endTime"].as_str())
                    .map(|(start, end)| text(format!("{start}–{end}")));
                days.chain(hours).collect()
            }
            "credits" => {
                let split = ["lecture", "exercise", "lab"]
                    .map(|part| row["creditSplit"][part].as_f64().unwrap_or_default());
                let split = split
                    .iter()
                    .any(|credits| *credits > 0.0)
                    .then(|| text(split.map(|credits| credits.to_string()).join("-")));
                let total = row["credits"]
                    .as_f64()
                    .map(|credits| text(credits.to_string()));
                total.into_iter().chain(split).collect()
            }
            _ => Vec::new(),
        };
        fields.insert(Some(field(group)), (Value::Object(parts), shown));
    }
    if !other.is_empty() {
        fields.insert(Some(field("other")), (Value::Object(other), Vec::new()));
    }
    fields
}

/// A preference's name, which one of that name, the part, and its value.
fn preference<'a>(
    key: &str,
    value: &Value,
) -> (&'a str, Option<&'a str>, Option<&'a str>, Option<RestoreText>) {
    let minutes = |value: &Value| {
        value.as_u64().map(|minutes| match minutes {
            0 => "0 min".to_owned(),
            days if days % 1440 == 0 => format!("{} d", days / 1440),
            hours if hours % 60 == 0 => format!("{} h", hours / 60),
            minutes => format!("{minutes} min"),
        })
    };
    if let Some(style) = key.strip_prefix("preference.siteStyle.") {
        let (site, part) = style.split_once('.').unwrap_or((style, ""));
        let site = match site {
            "lms" => "web.site.scienceLms",
            "kyomu" => "web.site.kyomu",
            "sciencePortal" => "web.site.sciencePortal",
            "tokyoPortal" => "webRouter.tokyoTechPortal",
            "tsubame" => "web.site.tsubame",
            _ => "restorePreview.syllabus",
        };
        let part = if part == "css" {
            "restorePreview.css"
        } else {
            "restorePreview.script"
        };
        return ("settings.siteStyles.title", Some(site), Some(part), None);
    }
    let shown = match value {
        Value::Bool(on) => Some(switch(*on)),
        Value::Number(_) => minutes(value).map(text),
        Value::Array(leads) => leads
            .iter()
            .map(minutes)
            .collect::<Option<Vec<_>>>()
            .filter(|leads| !leads.is_empty())
            .map(|leads| text(leads.join(", "))),
        Value::String(theme)
            if key == "preference.theme"
                && matches!(theme.as_str(), "warm" | "cool" | "paper" | "mist" | "moss") =>
        {
            Some(label(format!("settings.main.{theme}")))
        }
        _ => None,
    };
    let name = match key {
        "preference.theme" => "settings.main.theme",
        "preference.departmentId" => "settings.main.department",
        "preference.campusMapRoomView" => "settings.main.roomsOpenIn",
        "preference.customization.background" => "settings.appearance.backgroundImage",
        "preference.notifications.classes" => "settings.notification.classReminders",
        "preference.notifications.classLeadMinutes" => "settings.main.remindMeBeforeClasses",
        "preference.notifications.exams" => "settings.notification.examReminders",
        "preference.notifications.examLeadMinutes" => "settings.main.remindMeBeforeExams",
        "preference.notifications.quizzes" => "settings.main.countQuizzesAsExams",
        "preference.notifications.assignments" => "settings.notification.assignmentReminders",
        "preference.notifications.assignmentLeadMinutes" => {
            "settings.main.remindMeBeforeAssignmentDeadlines"
        }
        _ => "restorePreview.field.other",
    };
    (name, None, None, shown)
}

pub(super) fn changes(before: &Things, after: &Things) -> RestoreChanges {
    use RestoreEffect::*;
    let mut lists: [(RestoreEffect, Vec<(RestoreKind, RestoreItem)>); 3] = [
        (Returned, Vec::new()),
        (Changed, Vec::new()),
        (Removed, Vec::new()),
    ];
    let keys = before
        .0
        .keys()
        .chain(after.0.keys().filter(|key| !before.0.contains_key(*key)));
    for key in keys {
        let (old, new) = (before.0.get(key), after.0.get(key));
        let existed = old.is_some_and(|thing| thing.exists);
        let exists = new.is_some_and(|thing| thing.exists);
        let (list, fields) = match (existed, exists) {
            (false, true) => (0, Vec::new()),
            (true, false) => (2, Vec::new()),
            _ => {
                let fields = differences(old, new);
                if fields.is_empty() {
                    continue;
                }
                (1, fields)
            }
        };
        // Named as the person knows it now, if it is there now.
        let Some(thing) = old.or(new) else { continue };
        lists[list].1.push((
            key.0,
            RestoreItem {
                category: label(key.0.key()),
                name: thing.name.clone(),
                detail: thing.detail.clone(),
                fields,
            },
        ));
    }
    let sections = lists
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(effect, mut items)| {
            // Days in order, whichever course they are of.
            items.sort_by_key(|(kind, item)| match &item.detail {
                Some(RestoreText::Date { date }) => (*kind, Some(date.clone())),
                _ => (*kind, None),
            });
            RestoreSection {
                effect,
                title: label(match effect {
                    Returned => "restorePreview.returned",
                    Changed => "restorePreview.changed",
                    Removed => "restorePreview.removed",
                }),
                items: items.into_iter().map(|(_, item)| item).collect(),
            }
        })
        .collect();
    RestoreChanges { sections }
}

fn differences(old: Option<&Thing>, new: Option<&Thing>) -> Vec<RestoreField> {
    let labels = [old, new]
        .into_iter()
        .flatten()
        .flat_map(|thing| thing.fields.keys())
        .collect::<BTreeSet<_>>();
    labels
        .into_iter()
        .filter_map(|name| {
            let default = old
                .or(new)
                .and_then(|thing| thing.defaults.get(name))
                .cloned()
                .unwrap_or_default();
            // A side without the record has no data, and reads what there
            // is without it.
            let part = |thing: Option<&Thing>| {
                thing
                    .and_then(|thing| thing.fields.get(name))
                    .cloned()
                    .unwrap_or_else(|| (Value::Null, default.clone()))
            };
            let (old, new) = (part(old), part(new));
            if old.0 == new.0 {
                return None;
            }
            // Words that cannot tell the two apart say only that it changed.
            let told = old.1 != new.1;
            Some(RestoreField {
                name: name.as_ref().map(label),
                before: if told { old.1 } else { Vec::new() },
                after: if told { new.1 } else { Vec::new() },
            })
        })
        .collect()
}
