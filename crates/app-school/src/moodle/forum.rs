//! Announcements: a forum's posts as the token service lists them.
use super::{
    fields::{id, text},
    links::{attachment_links, plain_html},
};
use app_rules::school::lms::{ForumPost, LMS_WWWROOT};
use chrono::{DateTime, SecondsFormat};
use serde_json::Value;

/// A course read keeps this many of the newest posts, and of each forum.
pub(super) const POSTS_PER_COURSE: usize = 16;
pub(super) const POSTS_PER_FORUM: usize = 8;

/// Preserve the REST post's identity and timestamp through the course cache.
pub(super) fn forum_post(discussion: &Value) -> Option<ForumPost> {
    let post = id(discussion, "id")?;
    let thread = id(discussion, "discussion")?;
    let title = text(discussion, "subject").or_else(|| text(discussion, "name"));
    let posted_at = ["created", "timemodified", "modified"]
        .iter()
        .find_map(|key| discussion.get(*key)?.as_i64())
        .filter(|time| *time > 0)
        .and_then(|time| DateTime::from_timestamp(time, 0));
    let mut body_html = plain_html(text(discussion, "message").unwrap_or_default());
    body_html.push_str(&attachment_links(discussion, "attachments"));

    Some(ForumPost {
        id: format!("announcement-p{post}"),
        title: title.unwrap_or_default().to_owned(),
        posted_at: posted_at.map(|time| time.to_rfc3339_opts(SecondsFormat::Secs, true)),
        body_html,
        source_url: format!("{LMS_WWWROOT}/mod/forum/discuss.php?d={thread}"),
    })
}
