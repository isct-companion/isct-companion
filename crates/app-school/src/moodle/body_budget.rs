//! How much teacher text one course read keeps.
use app_rules::school::lms::ForumPost;
use std::sync::Mutex;

/// Teacher text kept per course read: 100,000 characters per body and 3,000,000 in
/// all, as before. Once spent, bodies are not replaced, so cached ones stay.
pub(crate) struct BodyBudget(Mutex<usize>);

impl BodyBudget {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(3_000_000))
    }

    pub(crate) fn take(&self, text: &str) -> Option<String> {
        let mut remaining = self.0.lock().ok()?;
        if *remaining == 0 {
            return None;
        }
        Some(take_chars(text, &mut remaining, 100_000))
    }

    /// One forum shares the same per-module and per-read allowance as an ordinary body.
    pub(crate) fn forum(
        &self,
        intro: &str,
        posts: Vec<ForumPost>,
    ) -> Option<(String, Vec<ForumPost>)> {
        let mut remaining = self.0.lock().ok()?;
        if *remaining == 0 {
            return None;
        }
        let initial = (*remaining).min(100_000);
        let mut left = initial;
        let intro = take_chars(intro, &mut left, initial);
        let mut kept = Vec::new();
        for mut post in posts {
            let metadata = post.id.len()
                + post.source_url.len()
                + post.title.chars().count()
                + post.posted_at.as_deref().map_or(0, str::len);
            if metadata > left {
                break;
            }
            left -= metadata;
            post.body_html = take_chars(&post.body_html, &mut left, initial);
            kept.push(post);
        }
        *remaining -= initial - left;
        Some((intro, kept))
    }
}

fn take_chars(text: &str, remaining: &mut usize, limit: usize) -> String {
    let end = text
        .char_indices()
        .nth(limit.min(*remaining))
        .map_or(text.len(), |(index, _)| index);
    let body = &text[..end];
    *remaining -= body.chars().count();
    body.to_owned()
}

#[cfg(test)]
#[path = "../tests/school__moodle__body_budget.rs"]
mod tests;
