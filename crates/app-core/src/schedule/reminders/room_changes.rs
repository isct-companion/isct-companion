//! The notice that the school changed the room of one of the person's courses.
use super::*;
use crate::data::course_rooms::{RoomChange, ROOM_CHANGE_DAYS};

/// A notice for each room the school changed for a course on the timetable,
/// due from the change until it is told or [`ROOM_CHANGE_DAYS`] old. Where the
/// person set a room of their own, the notice says that room stays.
pub(super) fn notices(
    workspace: &Value,
    school: &SchoolReads,
    language: ContentLanguage,
    now: DateTime<FixedOffset>,
    horizon: DateTime<FixedOffset>,
) -> Vec<NotificationItem> {
    let oldest = now - Duration::days(ROOM_CHANGE_DAYS);
    let today = tokyo_date(now);
    school
        .room_changes
        .iter()
        .filter(|change| (oldest..=horizon).contains(&change.changed_at.fixed_offset()))
        .filter_map(|change| {
            let course = array(workspace, "courses")
                .iter()
                .find(|row| visible(row) && row["offeringId"] == change.offering_id.as_str())?;
            let rooms = change
                .rooms
                .iter()
                .map(|(old, new)| format!("{old} → {new}"))
                .collect::<Vec<_>>()
                .join(", ");
            let own = own_room(workspace, course, change, &today);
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
                title: format!("{label} · {}", text(course, "title").unwrap_or_default()),
                body: if own { body } else { rooms },
                deep_link: "/today".into(),
                priority: NotificationPriority::Class,
            })
        })
        .collect()
}

/// Whether the person's own room stands where the school's changed: set on a
/// class still to come, or kept by a course they saved as their own.
fn own_room(workspace: &Value, course: &Value, change: &RoomChange, today: &str) -> bool {
    let dated = array(workspace, "scheduleOverrides").iter().any(|row| {
        visible(row)
            && row["courseId"] == course["id"]
            && text(row, "room").is_some_and(|room| !room.is_empty())
            && crate::schedule::occurrence::session_date(row).is_some_and(|date| date >= today)
    });
    let mut shown = array(course, "meetings")
        .iter()
        .filter_map(|meeting| text(meeting, "room"))
        .filter(|room| !room.is_empty())
        .peekable();
    dated
        || shown.peek().is_some()
            && !shown.any(|room| {
                change.rooms.iter().any(|(_, new)| {
                    new.split(" / ")
                        .any(|new| crate::schedule::same_rooms(room, new))
                })
            })
}
