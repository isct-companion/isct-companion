//! Announcements: a forum's posts as the token service lists them.
use super::links::{attachment_links, plain_html};
use app_rules::school::lms::{id_of, ForumPost, LMS_WWWROOT};
use serde_json::Value;

/// Preserve the REST post's identity and timestamp through the course cache.
pub(crate) fn forum_post(discussion: &Value) -> Option<ForumPost> {
    let post = id_of(discussion.get("id"))?;
    let thread = id_of(discussion.get("discussion"))?;
    let title = ["subject", "name"]
        .iter()
        .find_map(|key| discussion.get(*key)?.as_str())
        .unwrap_or_default();
    let posted_at = ["created", "timemodified", "modified"]
        .iter()
        .find_map(|key| discussion.get(*key)?.as_i64())
        .filter(|time| *time > 0)
        .and_then(|time| chrono::DateTime::from_timestamp(time, 0))
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    let mut body_html = plain_html(
        discussion
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    body_html.push_str(&attachment_links(discussion.get("attachments")));
    Some(ForumPost {
        id: format!("announcement-p{post}"),
        title: title.to_owned(),
        posted_at,
        body_html,
        source_url: format!("{LMS_WWWROOT}/mod/forum/discuss.php?d={thread}"),
    })
}
