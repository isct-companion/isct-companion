//! `lms.course/{id}` over the cookie.
use super::{read_outline, CookieTransport};
use crate::{
    hosts::{NetError, Response},
    moodle::{
        body_budget::BodyBudget,
        client::{lms_url, sign_in_redirect},
        forum::{POSTS_PER_COURSE, POSTS_PER_FORUM},
        outline::CourseOutline,
        reader::WORKERS,
        KeyError, MoodleClient, MoodleError,
    },
    pages::lms::{
        course_page_bodies, forum_discussion_links, forum_posts, module_body, module_page_matches,
        parse_resource_page,
    },
    session::Attempt,
};
use app_infra::http::host_failing;
use app_rules::school::lms::{is_lms_origin, ForumPost, ResolvedResource, LMS_PATH};
use futures_util::stream::{self, StreamExt};
use std::sync::Mutex;
use url::Url;

const COURSE_PAGE: &str = "course/view.php";
/// Activity pages read per course read, newest first.
const DETAILS_PER_COURSE: usize = 40;
/// Larger activity pages are not read.
const MAX_PAGE_CHARS: usize = 1_000_000;

/// The course-format outline, teacher text from the course page, then the
/// pages of the newest activities.
///
/// The cookie path has no modification times, so what is stored does not
/// narrow it: as before, each read re-reads the newest activities' pages and
/// the others keep their stored details. Every request ends before a failure
/// fails the key.
pub(in crate::moodle) async fn read_course(
    transport: &CookieTransport,
    attempt: &Attempt,
    course: u64,
    budget: &BodyBudget,
) -> Result<CourseOutline, KeyError> {
    let mut outline = read_outline(transport, attempt, course).await?;
    read_course_page(attempt, course, &mut outline, budget).await?;

    let newest = outline
        .modules
        .iter()
        .rev()
        .filter(|module| module.has_details())
        .take(DETAILS_PER_COURSE);
    let pages: Vec<ActivityPage> = newest
        .filter_map(|module| {
            Some(ActivityPage {
                cmid: module.id?,
                kind: module.kind.clone()?,
                url: module.url.clone().unwrap_or_default(),
            })
        })
        .collect();
    let posts_left = &Mutex::new(POSTS_PER_COURSE);
    let details: Vec<Result<_, KeyError>> = stream::iter(pages)
        .map(|page| async move {
            let detail = page
                .read(attempt, posts_left)
                .await
                .map_err(KeyError::at("mod/view.php"))?;
            Ok((page.cmid, detail))
        })
        .buffer_unordered(WORKERS)
        .collect()
        .await;

    for detail in details {
        let (cmid, detail) = detail?;
        let Some(module) = outline.module_mut(cmid) else {
            continue;
        };
        if let Some(body) = detail.body {
            module.describe(&body, detail.posts, budget);
        }
        if detail.resource.is_some() {
            module.resource_url = detail.resource;
        }
    }
    Ok(outline)
}

/// The teacher's text around the activities and in the section summaries.
async fn read_course_page(
    attempt: &Attempt,
    course: u64,
    outline: &mut CourseOutline,
    budget: &BodyBudget,
) -> Result<(), KeyError> {
    let mut url = lms_url(COURSE_PAGE).map_err(KeyError::at(COURSE_PAGE))?;
    url.query_pairs_mut().append_pair("id", &course.to_string());
    let html = MoodleClient::cookie_page(attempt, url.clone())
        .await
        .map_err(KeyError::at(COURSE_PAGE))?;

    let modules = outline.modules.iter().filter_map(|module| module.place());
    let sections = outline
        .sections
        .iter()
        .filter_map(|section| section.place());
    let bodies = course_page_bodies(&html, &url, modules, sections);
    for (cmid, body) in bodies.modules {
        if let Some(module) = outline.module_mut(cmid) {
            module.describe(&body, None, budget);
        }
    }
    for (id, body) in bodies.sections {
        if let Some(section) = outline.section_mut(id) {
            section.describe(&body, budget);
        }
    }
    Ok(())
}

/// The page of one activity (`mod/<kind>/view.php`).
struct ActivityPage {
    cmid: u64,
    kind: String,
    url: String,
}

/// What one activity page gave.
#[derive(Default)]
struct PageDetail {
    body: Option<String>,
    posts: Option<Vec<ForumPost>>,
    resource: Option<String>,
}

impl ActivityPage {
    /// Reads it as the former reader did: same-origin pages of the
    /// six kinds only, a direct redirect to a file is the file, and a page that
    /// is not this activity is ignored. Transient HTTP errors (408, 429, 5xx
    /// other than 500) and failed requests fail the key; 500 and other non-200
    /// answers (such as 403/404) are skipped so one broken or hidden activity
    /// does not fail the course.
    async fn read(
        &self,
        attempt: &Attempt,
        posts_left: &Mutex<usize>,
    ) -> Result<PageDetail, MoodleError> {
        let Some(url) = self.address() else {
            return Ok(PageDetail::default());
        };
        let response = MoodleClient::cookie_get(attempt, url.clone()).await?;
        if (300..400).contains(&response.status) {
            return Ok(PageDetail {
                resource: self.redirected(&response, &url)?,
                ..PageDetail::default()
            });
        }
        // 500 means this activity page crashed; failing the key would stall the
        // course while course/view.php already catches a site outage.
        if host_failing(response.status) && response.status != 500 {
            return Err(MoodleError::Net(NetError::Http(response.status)));
        }
        let Some(html) = self.shown(&response)? else {
            return Ok(PageDetail::default());
        };

        let posts = if self.kind == "forum" {
            Some(read_posts(attempt, &html, &url, posts_left).await?)
        } else {
            None
        };
        Ok(PageDetail {
            body: Some(module_body(&html, &url, &self.kind)),
            posts,
            resource: self.resource(&html, &url),
        })
    }

    fn address(&self) -> Option<Url> {
        let path = format!("{LMS_PATH}mod/{}/view.php", self.kind);
        let url = Url::parse(&self.url).ok()?;
        (is_lms_origin(&url) && url.path() == path).then_some(url)
    }

    /// The file, or a URL module's site, it redirects straight to.
    fn redirected(&self, response: &Response, url: &Url) -> Result<Option<String>, MoodleError> {
        let Some(location) = response.location() else {
            return Ok(None);
        };
        if sign_in_redirect(&location, url) {
            return Err(MoodleError::SignInRequired);
        }
        let Ok(next) = url.join(&location) else {
            return Ok(None);
        };
        let file = is_lms_origin(&next) && next.path().contains("/pluginfile.php/");
        let external = self.kind == "url" && next.scheme() == "https" && !is_lms_origin(&next);
        Ok((file || external).then(|| next.into()))
    }

    /// The page's HTML, when it is this activity's.
    fn shown(&self, response: &Response) -> Result<Option<String>, MoodleError> {
        let is_html = response
            .content_type()
            .is_some_and(|kind| kind.contains("text/html"));
        if response.status != 200 || !is_html {
            return Ok(None);
        }
        let html = response.text()?;
        let shown = html.len() <= MAX_PAGE_CHARS && module_page_matches(&html, self.cmid);
        Ok(shown.then_some(html))
    }

    fn resource(&self, html: &str, url: &Url) -> Option<String> {
        if !matches!(self.kind.as_str(), "resource" | "url") {
            return None;
        }
        match parse_resource_page(html, url, &self.kind) {
            ResolvedResource::File { url } | ResolvedResource::External { url } => Some(url),
            _ => None,
        }
    }
}

/// The newest posts of the forum page `html`, as many as its share and what
/// the course has left (`posts_left`) allow.
async fn read_posts(
    attempt: &Attempt,
    html: &str,
    url: &Url,
    posts_left: &Mutex<usize>,
) -> Result<Vec<ForumPost>, MoodleError> {
    let links = forum_discussion_links(html, url);
    let take = {
        let mut left = posts_left
            .lock()
            .map_err(|_| MoodleError::Malformed("forum share"))?;
        let take = links.len().min(POSTS_PER_FORUM).min(*left);
        *left -= take;
        take
    };

    let mut posts = Vec::new();
    for link in links.into_iter().take(take) {
        let page = MoodleClient::cookie_page(attempt, link.clone()).await?;
        if page.len() <= MAX_PAGE_CHARS {
            posts.extend(forum_posts(&page, &link));
        }
    }
    Ok(posts)
}
