//! The notice that the school changed the room of one of the person's courses.

use crate::schedule::course_rooms::{taken_courses, RoomChange, ROOM_CHANGE_DAYS};
use crate::schedule::reminders::{NotificationItem, NotificationPriority};
use crate::schedule::school_reads::SchoolReads;
use crate::text::locale::ContentLanguage;
use crate::workspace::contracts::{Course, ScheduleChange};
use crate::workspace::dates::tokyo_date;
use crate::workspace::rows;
use chrono::{DateTime, Duration, FixedOffset};
use serde_json::Value;

/// A notice for each room the school changed for a course the person still
/// takes, due from the change until it is told or [`ROOM_CHANGE_DAYS`] old. Two
/// spellings of one room are no change (`crate::rooms`), so without a room
/// table nothing is told yet. Where the
/// person set a room of their own, the notice says that room stays.
pub(crate) fn notices(
    workspace: &Value,
    school: &SchoolReads,
    language: ContentLanguage,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
) -> Vec<NotificationItem> {
    if school.rooms.table().rooms().is_empty() {
        return Vec::new();
    }
    let oldest = now - Duration::days(ROOM_CHANGE_DAYS);
    let today = tokyo_date(now);
    let taken = taken_courses(workspace).unwrap_or_default();
    school
        .room_changes
        .iter()
        .filter(|change| (oldest..=horizon).contains(&change.changed_at.fixed_offset()))
        .filter_map(|change| {
            let course = taken
                .iter()
                .find(|course| course.offering_id.as_ref() == Some(&change.offering_id))?;
            let shown = |raw| school.rooms.label(raw);
            let rooms = change
                .told(school.rooms.table())
                .map(|(old, new)| format!("{} → {}", shown(old), shown(new)))
                .collect::<Vec<_>>()
                .join(", ");
            if rooms.is_empty() {
                return None;
            }
            let own = own_room(workspace, school, course, change, &today);
            // The notice is the app's own text, so it follows a Chinese UI.
            let chinese = workspace
                .pointer("/settings/locale")
                .and_then(Value::as_str)
                == Some("zh");
            let (label, body) = match (chinese, language) {
                (true, _) => ("教室变更", format!("学校公布：{rooms}。你设置的教室不变。")),
                (_, ContentLanguage::Ja) => (
                    "教室変更",
                    format!("学校の発表：{rooms}。自分で設定した教室はそのままです。"),
                ),
                (_, ContentLanguage::En) => (
                    "Room changed",
                    format!("School: {rooms}. The room you set is kept."),
                ),
            };
            Some(NotificationItem {
                key: format!(
                    "room:{}:{}",
                    change.offering_id,
                    change.changed_at.timestamp_millis()
                ),
                at: change.changed_at.fixed_offset().max(now).to_rfc3339(),
                title: format!("{label} · {}", course.title),
                body: if own { body } else { rooms },
                deep_link: "/today".into(),
                priority: NotificationPriority::Class,
            })
        })
        .collect()
}

/// Whether the person's own room stands where the school's changed: set on a
/// class still to come, or kept by a course they saved as their own.
fn own_room(
    workspace: &Value,
    school: &SchoolReads,
    course: &Course,
    change: &RoomChange,
    today: &str,
) -> bool {
    let table = school.rooms.table();
    let dated = rows::all::<ScheduleChange>(workspace).any(|own| {
        own.course_id.as_ref() == Some(&course.meta.id)
            && own.room.as_ref().is_some_and(|room| !room.is_empty())
            && own.session_date().is_some_and(|date| date >= today)
    }) || crate::schedule::occurrence::recorded_lessons(workspace)
        .iter()
        .any(|own| {
            own.course == course.meta.id && own.room && own.shown.to_string().as_str() >= today
        });
    let mut shown = course
        .meetings
        .iter()
        .map(|meeting| meeting.room.as_str())
        .filter(|room| !room.is_empty())
        .peekable();
    dated
        || shown.peek().is_some()
            && !shown.any(|room| change.told(table).any(|(_, new)| table.same(room, new)))
}
