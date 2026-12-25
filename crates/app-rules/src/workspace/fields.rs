//! What the fields of a person's records are, for each reader that has to
//! know which belong together: the merge (`edit_history`) and the restore
//! preview.

/// Fields that only mean something together: merged as one, and shown as one
/// part of a restore preview. The names are the merge history's, kept in
/// stored records: renaming one forgets when its fields were written.
pub(crate) const GROUPS: &[(&str, &str, &[&str])] = &[
    (
        "schedule_overrides",
        "when",
        &["date", "periods", "startTime", "endTime"],
    ),
    ("calendar_exceptions", "day", &["type", "replacementDay"]),
    ("personal_events", "when", &["days", "startTime", "endTime"]),
    (
        "intensive_schedules",
        "when",
        &["from", "to", "periods", "days"],
    ),
    ("manual_courses", "credits", &["credits", "creditSplit"]),
];
/// Lists merged item by item: the field, and what names an item (the item
/// itself when empty; such a list is in its items' order, another in the order
/// they were written).
pub(crate) const LISTS: &[(&str, &str, &str)] = &[
    ("course_overrides", "lessonLog", "occurrence"),
    ("course_overrides", "extraClasses", ""),
    ("course_overrides", "rooms", "slot"),
    ("session_records", "placed", ""),
    ("terms", "value", ""),
];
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

/// The record field the edit history is kept in (`merge::edit_history`). Views
/// never carry it.
pub const HISTORY: &str = "history";

/// What a device's name gains in a write time the one-time conversion of an
/// old format wrote (slotledger `7crxyp`). Such a write is no one's edit: it
/// never brings a removed record back.
pub const CONVERSION_MARK: &str = "~converted";

/// Whether the device of a write time is one the conversion wrote.
pub fn by_conversion(device: &str) -> bool {
    device.ends_with(CONVERSION_MARK)
}
