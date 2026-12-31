//! The notice that the school changed the room of one of the person's courses.

use crate::schedule::course_rooms::{taken_courses, RoomChange, ROOM_CHANGE_DAYS};
use crate::schedule::occurrence::recorded_lessons;
use crate::schedule::reminders::{NotificationItem, NotificationPriority};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::{Course, Workspace};
use crate::workspace::dates::tokyo_date;
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset};

/// A notice for each room the school changed for a course the person still
/// takes, due from the change until it is told or [`ROOM_CHANGE_DAYS`] old. Two
/// spellings of one room are no change (`crate::rooms`), so without a room
/// table nothing is told yet. Where the
/// person set a room of their own, the notice says that room stays.
pub(crate) fn notices(
    workspace: &Workspace,
    school: &SchoolReads,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
) -> Vec<NotificationItem> {
    if school.rooms.table().rooms().is_empty() {
        return Vec::new();
    }
    let oldest = now - Duration::days(ROOM_CHANGE_DAYS);
    let today = tokyo_date(now);
    let taken = taken_courses(workspace).unwrap_or_default();

    let changes = school.room_changes.iter();
    let recent =
        changes.filter(|change| (oldest..=horizon).contains(&change.changed_at.fixed_offset()));
    recent
        .filter_map(|change| {
            let mut taken = taken.iter();
            let course =
                taken.find(|course| course.offering_id.as_ref() == Some(&change.offering_id))?;
            let rooms = changed_rooms(school, change)?;
            let own = own_room(workspace, school, course, change, &today);
            let (label, body) = room_change_text(workspace, rooms, own);
            Some(NotificationItem {
                key: format!(
                    "room:{}:{}",
                    change.offering_id,
                    change.changed_at.timestamp_millis()
                ),
                at: change.changed_at.fixed_offset().max(now).to_rfc3339(),
                title: format!("{label} · {}", course.title),
                body,
                deep_link: "/today".into(),
                priority: NotificationPriority::Class,
            })
        })
        .collect()
}

/// The rooms that changed, as `old → new`; none when only their spelling did.
fn changed_rooms(school: &SchoolReads, change: &RoomChange) -> Option<String> {
    let shown = |raw| school.rooms.label(raw);
    let told = change.told(school.rooms.table());
    let rooms: Vec<_> = told
        .map(|(old, new)| format!("{} → {}", shown(old), shown(new)))
        .collect();
    (!rooms.is_empty()).then(|| rooms.join(", "))
}

/// The notice's label and body. It is the app's own text, so it follows a
/// Chinese UI.
fn room_change_text(workspace: &Workspace, rooms: String, own: bool) -> (&'static str, String) {
    let chinese = workspace.settings.locale == "zh";
    let (label, kept) = match (chinese, workspace.settings.language()) {
        (true, _) => ("教室变更", format!("学校公布：{rooms}。你设置的教室不变。")),
        (_, ContentLanguage::Ja) => {
            ("教室変更", format!("学校の発表：{rooms}。自分で設定した教室はそのままです。"))
        }
        (_, ContentLanguage::En) => {
            ("Room changed", format!("School: {rooms}. The room you set is kept."))
        }
    };
    (label, if own { kept } else { rooms })
}

/// Whether the person's own room stands where the school's changed: set on a
/// class still to come, or kept by a course they saved as their own.
fn own_room(
    workspace: &Workspace,
    school: &SchoolReads,
    course: &Course,
    change: &RoomChange,
    today: &str,
) -> bool {
    let mut changes = rows::visible(&workspace.schedule_overrides).map(|row| &row.change);
    let changed = changes.any(|own| {
        own.course_id.as_ref() == Some(&course.meta.id)
            && own.room.as_ref().is_some_and(|room| !room.is_empty())
            && own.session_date().is_some_and(|date| date >= today)
    });
    let recorded = || {
        let mut lessons = recorded_lessons(workspace).into_iter();
        lessons.any(|own| {
            own.course == course.meta.id && own.room && own.shown.to_string().as_str() >= today
        })
    };
    if changed || recorded() {
        return true;
    }

    let table = school.rooms.table();
    let meetings = course.meetings.iter().map(|meeting| meeting.room.as_str());
    let shown: Vec<_> = meetings.filter(|room| !room.is_empty()).collect();
    let takes_new = |room: &&str| change.told(table).any(|(_, new)| table.same(room, new));
    !shown.is_empty() && !shown.iter().any(takes_new)
}
