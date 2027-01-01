//! What the fields of a person's records are, for each reader that has to
//! know which belong together: the merge (`merge::units`) and the restore
//! preview.

/// Fields that only mean something together: merged as one, and shown as one
/// part of a restore preview. The names are the user document's keys:
/// renaming one loses what is stored under it.
const GROUPS: &[(&str, &str, &[&str])] = &[
    ("schedule_overrides", "when", &["date", "periods", "startTime", "endTime"]),
    ("calendar_exceptions", "day", &["type", "replacementDay"]),
    ("personal_events", "when", &["days", "startTime", "endTime"]),
    ("intensive_schedules", "when", &["from", "to", "periods", "days"]),
    ("manual_courses", "credits", &["credits", "creditSplit"]),
];
/// A list merged item by item. An item is named by its `key`, or by itself where
/// there is none; such a list is in its items' order, another in the order they
/// were written.
pub(crate) struct ItemList {
    pub(crate) table: &'static str,
    pub(crate) field: &'static str,
    pub(crate) key: Option<&'static str>,
}

const LISTS: [ItemList; 5] = [
    ItemList {
        table: "course_overrides",
        field: "extraClasses",
        key: None,
    },
    ItemList {
        table: "course_overrides",
        field: "lessonLog",
        key: Some("occurrence"),
    },
    ItemList {
        table: "course_overrides",
        field: "rooms",
        key: Some("slot"),
    },
    ItemList {
        table: "session_records",
        field: "placed",
        key: None,
    },
    ItemList {
        table: "terms",
        field: "value",
        key: None,
    },
];

/// The lists of a record of `kind` that merge item by item.
pub(crate) fn item_lists(kind: &str) -> impl Iterator<Item = &'static ItemList> + '_ {
    LISTS.iter().filter(move |list| list.table == kind)
}

/// Switches that are off until someone turns them on: a new record writing
/// `false` is no edit of them.
pub(crate) const SWITCHES: &[(&str, &str)] = &[
    ("assignment_marks", "hidden"),
    ("assignment_marks", "pinned"),
    ("schedule_overrides", "hidden"),
];

/// The group `field` of a record of `kind` (its table, or a setting's key)
/// belongs to.
pub fn group(kind: &str, field: &str) -> Option<&'static str> {
    GROUPS
        .iter()
        .find(|(table, _, fields)| *table == kind && fields.contains(&field))
        .map(|(_, unit, _)| *unit)
}

/// Whether `unit` of a record of `kind` is a group of fields.
pub(crate) fn is_group(kind: &str, unit: &str) -> bool {
    GROUPS
        .iter()
        .any(|(table, name, _)| *table == kind && *name == unit)
}

/// Where a class-session record says when each of its fields was written, and
/// where backup formats before 11 said it of every record
/// (`merge::old_copy`). Views of other records never carry it.
pub const HISTORY: &str = "history";

/// The id an old row had, on a row that now goes by what it is about: the
/// conversion of old class-session changes names its records by it
/// (`schedule::occurrence::lessons::converted`).
pub const LEGACY_ID: &str = "legacyId";

/// When and on which device a field was written, ordered by milliseconds, then
/// device. The number between is a revision old backups hold; it is 0 now.
#[derive(
    Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord,
)]
pub struct Stamp(pub i64, pub u64, pub String);

/// A conversion is ordered just after the input it replaces. The suffix
/// distinguishes an inferred choice or retirement from a user's edit.
const CONVERSION_MARK: &str = "~converted";

impl Stamp {
    pub fn conversion_time(&self) -> Self {
        Self(self.0, self.1, format!("{}{CONVERSION_MARK}", self.2))
    }

    pub(crate) fn by_conversion(&self) -> bool {
        self.2.ends_with(CONVERSION_MARK)
    }
}

/// When each field of a record was written, as its row says it (`HISTORY`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FieldTimes {
    pub fields: std::collections::BTreeMap<String, Stamp>,
}

/// Per-field writes (including clears) and the deletion, if still in effect.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub fields: std::collections::BTreeMap<String, Stamp>,
    pub deleted: Option<Stamp>,
}
