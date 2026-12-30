//! `lms.course/{id}` over REST.
use super::TokenTransport;
use crate::{
    moodle::{
        body_budget::BodyBudget,
        envelope::has_warnings,
        fields::{id, list, text},
        forum::{forum_post, POSTS_PER_COURSE, POSTS_PER_FORUM},
        links::{attachment_links, plain_html},
        outline::{folder_tree, ContentFile, CourseContents, CourseOutline, OutlineModule},
        reader::WORKERS,
        KeyError, MoodleError, MoodleFunction,
    },
    session::Attempt,
};
use app_rules::school::lms::{ForumPost, StoredModule};
use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;

/// `core_course_get_contents` in full on every read (only a full read sees
/// new, hidden and removed modules), then module details from the per-kind
/// `*_by_courses` getters and forum discussions.
///
/// A getter is called only when one of its kind's visible modules changed:
/// a module whose content stamp equals the stored one and whose body is
/// stored keeps that body. Assignments and forums list no contents, so their
/// details are always read. Any failed request fails the key.
pub(in crate::moodle) async fn read_course(
    transport: &TokenTransport,
    attempt: &Attempt,
    course: u64,
    stored: &HashMap<u64, StoredModule>,
    budget: &BodyBudget,
) -> Result<CourseOutline, KeyError> {
    let read = CourseRead { transport, attempt, course };
    let CourseContents { mut outline, files } = read.contents().await?;
    let details = read.details(&outline, &files, stored).await?;
    let mut posts = read.announcements(&details.forums).await?;

    for module in &mut outline.modules {
        let Some(cmid) = module.id.filter(|_| module.has_details()) else {
            continue;
        };
        let detail = details.modules.get(&cmid);
        let described = match (detail, posts.remove(&cmid)) {
            (None, None) => false,
            (detail, posts) => {
                let body = detail.map_or("", |detail| detail.body.as_str());
                module.describe(body, posts, budget)
            }
        };
        // An unchanged module whose getter was not called keeps its stored
        // body: the outline's description must not replace it.
        if !described && is_unchanged(module, stored) {
            module.body_html = None;
        }
        if let Some(link) = detail.and_then(|detail| detail.link.clone()) {
            module.resource_url = Some(link);
        }
    }
    Ok(outline)
}

fn is_unchanged(module: &OutlineModule, stored: &HashMap<u64, StoredModule>) -> bool {
    let known = module.id.and_then(|cmid| stored.get(&cmid));
    module.modified.is_some()
        && known.is_some_and(|known| known.has_body && known.modified == module.modified)
}

/// One read of a course.
struct CourseRead<'a> {
    transport: &'a TokenTransport,
    attempt: &'a Attempt,
    course: u64,
}

/// What the getters say of the course's modules.
#[derive(Default)]
struct CourseDetails {
    modules: HashMap<u64, ModuleDetail>,
    forums: Vec<Forum>,
}

struct ModuleDetail {
    body: String,
    /// Where a URL module leads.
    link: Option<String>,
}

struct Forum {
    id: u64,
    cmid: u64,
}

impl CourseDetails {
    /// Keeps `body` for the module `cmid` names, if it names one.
    fn add(&mut self, cmid: Option<u64>, body: String) {
        if let Some(cmid) = cmid {
            self.modules.insert(cmid, ModuleDetail { body, link: None });
        }
    }
}

impl CourseRead<'_> {
    async fn contents(&self) -> Result<CourseContents, KeyError> {
        let function = MoodleFunction::CourseContents;
        let answer = self
            .transport
            .call_bulk(self.attempt, function, &json!({"courseid": self.course}))
            .await
            .map_err(KeyError::at(function.name()))?;
        CourseContents::parse(&answer).ok_or_else(|| {
            KeyError::new(function.name(), MoodleError::Malformed("course contents"))
        })
    }

    async fn getter(&self, function: MoodleFunction) -> Result<Value, KeyError> {
        self.transport
            .read_of_course(self.attempt, function, self.course)
            .await
    }

    async fn details(
        &self,
        outline: &CourseOutline,
        files: &HashMap<u64, Vec<ContentFile>>,
        stored: &HashMap<u64, StoredModule>,
    ) -> Result<CourseDetails, KeyError> {
        let changed = |kind: &str| {
            outline.modules.iter().any(|module| {
                module.is_open() && module.is_kind(kind) && !is_unchanged(module, stored)
            })
        };
        let mut details = CourseDetails::default();

        if changed("page") {
            let answer = self.getter(MoodleFunction::PageGetPagesByCourses).await?;
            for page in list(&answer, "pages") {
                let content = plain_html(text(page, "content").unwrap_or_default());
                details.add(id(page, "coursemodule"), format!("{}\n{content}", intro(page)));
            }
        }
        if changed("resource") {
            let answer = self
                .getter(MoodleFunction::ResourceGetResourcesByCourses)
                .await?;
            for resource in list(&answer, "resources") {
                details.add(id(resource, "coursemodule"), intro(resource));
            }
        }
        if changed("folder") {
            let answer = self
                .getter(MoodleFunction::FolderGetFoldersByCourses)
                .await?;
            for folder in list(&answer, "folders") {
                let cmid = id(folder, "coursemodule");
                let tree = cmid.and_then(|cmid| files.get(&cmid));
                let tree = tree.map_or_else(String::new, |files| folder_tree(files));
                details.add(cmid, format!("{}\n{tree}", intro(folder)));
            }
        }
        if changed("url") {
            let answer = self.getter(MoodleFunction::UrlGetUrlsByCourses).await?;
            for url in list(&answer, "urls") {
                if let Some(cmid) = id(url, "coursemodule") {
                    let link = text(url, "externalurl")
                        .filter(|link| link.starts_with("https://") || link.starts_with("http://"));
                    let detail = ModuleDetail {
                        body: intro(url),
                        link: link.map(str::to_owned),
                    };
                    details.modules.insert(cmid, detail);
                }
            }
        }
        if changed("assign") {
            let answer = self.getter(MoodleFunction::AssignGetAssignments).await?;
            let assignments = list(&answer, "courses")
                .iter()
                .flat_map(|course| list(course, "assignments"));
            for assignment in assignments {
                let attachments = if assignment.get("introattachments").is_some() {
                    attachment_links(assignment, "introattachments")
                } else {
                    attachment_links(assignment, "introfiles")
                };
                let body = format!("{}{attachments}", intro(assignment));
                details.add(id(assignment, "cmid"), body);
            }
        }
        if changed("forum") {
            let answer = self.getter(MoodleFunction::ForumGetForumsByCourses).await?;
            for forum in answer.as_array().into_iter().flatten() {
                if let (Some(id), Some(cmid)) = (id(forum, "id"), id(forum, "cmid")) {
                    details.add(Some(cmid), intro(forum));
                    details.forums.push(Forum { id, cmid });
                }
            }
        }
        Ok(details)
    }

    /// The newest discussions of each forum, within the course's share, by
    /// the forum's cmid. Every request ends before a failure fails the key.
    async fn announcements(
        &self,
        forums: &[Forum],
    ) -> Result<HashMap<u64, Vec<ForumPost>>, KeyError> {
        let mut left = POSTS_PER_COURSE;
        let mut reads = Vec::new();
        for forum in forums {
            let count = left.min(POSTS_PER_FORUM);
            left -= count;
            if count > 0 {
                reads.push(self.newest_posts(forum, count));
            }
        }

        let posts: Vec<Result<_, KeyError>> = stream::iter(reads)
            .buffer_unordered(WORKERS)
            .collect()
            .await;
        posts.into_iter().collect()
    }

    async fn newest_posts(
        &self,
        forum: &Forum,
        count: usize,
    ) -> Result<(u64, Vec<ForumPost>), KeyError> {
        let function = MoodleFunction::ForumGetForumDiscussions;
        let args = json!({"forumid": forum.id, "sortorder": -1, "page": 0, "perpage": count});
        let answer = self.transport.read(self.attempt, function, &args).await?;
        if has_warnings(&answer) {
            return Err(KeyError::new(function.name(), MoodleError::Partial));
        }
        let discussions = list(&answer, "discussions").iter().take(count);
        Ok((forum.cmid, discussions.filter_map(forum_post).collect()))
    }
}

fn intro(record: &Value) -> String {
    plain_html(text(record, "intro").unwrap_or_default())
}
