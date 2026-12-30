//! A forum's discussions, and the posts on a discussion's page.
use super::{collapse_whitespace, element_by_id, lms_path, markup::Writer, select_all, text_of};
use app_rules::school::lms::{is_lms_origin, ForumPost};
use regex::Regex;
use scraper::{ElementRef, Html};
use std::collections::HashSet;
use url::Url;

/// Discussion links of a forum page in page order, each once, as
/// `discuss.php?d=<id>`.
pub(crate) fn forum_discussion_links(html: &str, page_url: &Url) -> Vec<Url> {
    let page = Html::parse_document(html);
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for link in select_all(page.root_element(), "a[href]") {
        let Some(mut url) = link
            .value()
            .attr("href")
            .and_then(|raw| page_url.join(raw).ok())
        else {
            continue;
        };
        if !is_lms_origin(&url) || url.path() != lms_path("mod/forum/discuss.php") {
            continue;
        }
        let Some(id) = url
            .query_pairs()
            .find(|(key, _)| key == "d")
            .map(|(_, value)| value.into_owned())
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        url.set_fragment(None);
        url.set_query(Some(&format!("d={id}")));
        if seen.insert(id) {
            links.push(url);
        }
    }
    links
}

/// Read post identity and metadata separately from the teacher's HTML.
pub(crate) fn forum_posts(html: &str, page_url: &Url) -> Vec<ForumPost> {
    let page = Html::parse_document(html);
    let writer = Writer {
        base: page_url,
        skip: HashSet::new(),
    };
    let mut posts = Vec::new();
    for post in page
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        let Some(number) = post.value().id().and_then(|id| id.strip_prefix('p')) else {
            continue;
        };
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Some(content) = element_by_id(&page, &format!("post-content-{number}")) else {
            continue;
        };
        let title = select_all(post, "h3")
            .first()
            .map(|h| collapse_whitespace(&text_of(*h)))
            .unwrap_or_default();
        let posted_at = select_all(post, "time").first().and_then(|time| {
            time.value()
                .attr("datetime")
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|date| date.to_rfc3339())
                .or_else(|| japanese_post_date(&text_of(*time)))
        });
        let mut body_html = writer.outer(*content);
        for link in select_all(post, "a[href]") {
            let inside = link
                .ancestors()
                .any(|ancestor| ancestor.id() == content.id());
            let attachment = link
                .value()
                .attr("href")
                .and_then(|raw| page_url.join(raw).ok())
                .is_some_and(|url| url.path().contains("/pluginfile.php/"));
            if attachment && !inside {
                body_html.push_str(&writer.outer(*link));
            }
        }
        posts.push(ForumPost {
            id: format!("announcement-p{number}"),
            title,
            source_url: page_url.to_string(),
            posted_at,
            body_html,
        });
    }
    posts
}

/// The post date Moodle prints (`2026年 4月 13日 10:00`, Japan time) as
/// RFC 3339.
fn japanese_post_date(label: &str) -> Option<String> {
    static DATE: std::sync::LazyLock<Result<Regex, regex::Error>> =
        std::sync::LazyLock::new(|| {
            Regex::new(r"(\d{4})年\s*(\d{1,2})月\s*(\d{1,2})日.*?(\d{1,2}):(\d{2})")
        });
    let parts = DATE.as_ref().ok()?.captures(label)?;
    let number = |index| parts.get(index)?.as_str().parse::<u32>().ok();
    let date = chrono::NaiveDate::from_ymd_opt(
        parts.get(1)?.as_str().parse().ok()?,
        number(2)?,
        number(3)?,
    )?;
    let time = date.and_hms_opt(number(4)?, number(5)?, 0)?;
    let jst = chrono::FixedOffset::east_opt(9 * 3600)?;
    Some(
        time.and_local_timezone(jst)
            .single()?
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
    )
}
