//! `lms.course`: a course's outline of sections and modules, and the details
//! a read puts onto it.
use super::{
    body_budget::BodyBudget,
    error::required_list,
    fields::{flag, id, list, stated_integer, text},
    links::{escape_html, non_empty_html, plain_file_url},
    KeyError, MoodleFunction,
};
use crate::pages::{lms::Place, SchoolParseError};
use app_rules::school::lms::{decode_entities, lms_url, ForumPost, LmsCourseContent};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Every activity kind whose details a course read fills in.
const DETAIL_MODULES: [&str; 6] = ["resource", "folder", "url", "page", "forum", "assign"];
const MAX_ITEMS: usize = 5_000;

/// The outline of one course as an answer lists it. Whether its modules are
/// complete enough to keep is for [`validate_course`] to say.
#[derive(Clone, Debug, Default)]
pub(crate) struct CourseOutline {
    pub(super) sections: Vec<OutlineSection>,
    pub(super) modules: Vec<OutlineModule>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OutlineSection {
    id: Option<u64>,
    number: Option<i64>,
    title: Option<String>,
    visible: Option<bool>,
    /// The id of its element on the course page.
    anchor: Option<String>,
    body_html: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OutlineModule {
    pub(super) id: Option<u64>,
    section_id: Option<u64>,
    /// The activity's type (`resource`, `assign`, …).
    pub(super) kind: Option<String>,
    name: Option<String>,
    pub(super) url: Option<String>,
    visible: Option<bool>,
    uservisible: Option<bool>,
    /// The id of its element on the course page.
    anchor: Option<String>,
    /// The newest `timemodified` of its contents. An assignment or a forum
    /// lists none, so its details cannot be known unchanged.
    pub(super) modified: Option<i64>,
    pub(super) body_html: Option<String>,
    /// The file or link a resource or URL module leads to.
    pub(super) resource_url: Option<String>,
    forum_posts: Option<Vec<ForumPost>>,
}

/// A downloadable file listed by `core_course_get_contents`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContentFile {
    pub(crate) name: String,
    pub(crate) url: String,
}

/// `core_course_get_contents`: the outline, with section summaries and
/// on-page descriptions as bodies, and the files each module lists.
pub(crate) struct CourseContents {
    pub(crate) outline: CourseOutline,
    pub(crate) files: HashMap<u64, Vec<ContentFile>>,
}

impl CourseContents {
    /// `None` for an answer that is no list of sections with ids.
    pub(crate) fn parse(answer: &Value) -> Option<Self> {
        let mut outline = CourseOutline::default();
        let mut files = HashMap::new();
        for section in answer.as_array()? {
            let section_id = id(section, "id")?;
            outline
                .sections
                .push(OutlineSection::listed(section_id, section));
            for module in list(section, "modules") {
                let Some(cmid) = id(module, "id") else {
                    continue;
                };
                let listed = module_files(module);
                outline
                    .modules
                    .push(OutlineModule::listed(cmid, section_id, module, &listed));
                files.insert(cmid, listed);
            }
        }
        Some(Self { outline, files })
    }
}

impl CourseOutline {
    /// The outline `core_courseformat_get_state` answers, `{section, cm}`.
    pub(crate) fn parse_state(state: &Value, function: MoodleFunction) -> Result<Self, KeyError> {
        let sections = required_list(state, "section", function)?;
        let modules = required_list(state, "cm", function)?;
        Ok(Self {
            sections: sections.iter().map(OutlineSection::parse_state).collect(),
            modules: modules.iter().map(OutlineModule::parse_state).collect(),
        })
    }

    pub(super) fn module_mut(&mut self, cmid: u64) -> Option<&mut OutlineModule> {
        self.modules
            .iter_mut()
            .find(|module| module.id == Some(cmid))
    }

    pub(super) fn section_mut(&mut self, id: u64) -> Option<&mut OutlineSection> {
        self.sections
            .iter_mut()
            .find(|section| section.id == Some(id))
    }
}

impl OutlineSection {
    fn listed(id: u64, section: &Value) -> Self {
        let number = section.get("section").and_then(Value::as_i64).unwrap_or(0);
        Self {
            id: Some(id),
            number: Some(number),
            title: Some(text(section, "name").unwrap_or_default().to_owned()),
            visible: Some(flag(section, "visible", true) && flag(section, "uservisible", true)),
            anchor: Some(format!("section-{number}")),
            body_html: non_empty_html(text(section, "summary")),
        }
    }

    fn parse_state(section: &Value) -> Self {
        Self {
            id: id(section, "id"),
            number: stated_integer(section, "number"),
            title: text(section, "title").map(str::to_owned),
            visible: section.get("visible").and_then(Value::as_bool),
            anchor: text(section, "anchor").map(str::to_owned),
            body_html: None,
        }
    }

    /// Where it stands on the course page.
    pub(super) fn place(&self) -> Option<Place> {
        let anchor = self.anchor.clone().filter(|anchor| !anchor.is_empty());
        Some(Place {
            id: self.id?,
            anchor: anchor.unwrap_or_else(|| format!("section-{}", self.number.unwrap_or(0))),
            link: None,
        })
    }

    pub(super) fn describe(&mut self, body: &str, budget: &BodyBudget) {
        if let Some(body) = budget.take(body) {
            self.body_html = Some(body);
        }
    }

    /// The record `LmsCourseContent` holds.
    fn into_record(self) -> Value {
        let mut record = Map::new();
        put(&mut record, "id", self.id);
        put(&mut record, "number", self.number);
        put(&mut record, "title", self.title.as_deref().map(decode_entities));
        put(&mut record, "visible", self.visible);
        put(&mut record, "anchor", self.anchor);
        put(&mut record, "bodyHtml", self.body_html);
        record.into()
    }
}

impl OutlineModule {
    fn listed(cmid: u64, section_id: u64, module: &Value, files: &[ContentFile]) -> Self {
        let contents = list(module, "contents");
        let kind = text(module, "modname").unwrap_or_default();
        let resource_url = match kind {
            "resource" => files.first().map(|file| file.url.clone()),
            // A URL module's single entry is the link itself.
            "url" => contents
                .iter()
                .find(|entry| text(entry, "type") == Some("url"))
                .and_then(|entry| text(entry, "fileurl"))
                .map(|raw| plain_file_url(raw).unwrap_or_else(|| raw.to_owned())),
            _ => None,
        };
        Self {
            id: Some(cmid),
            section_id: Some(section_id),
            kind: Some(kind.to_owned()),
            name: Some(text(module, "name").unwrap_or_default().to_owned()),
            url: text(module, "url").map(str::to_owned),
            visible: Some(flag(module, "visible", true)),
            uservisible: Some(flag(module, "uservisible", true)),
            anchor: Some(format!("module-{cmid}")),
            modified: contents
                .iter()
                .filter_map(|entry| entry.get("timemodified").and_then(Value::as_i64))
                .max()
                .filter(|modified| *modified > 0),
            body_html: non_empty_html(text(module, "description")),
            resource_url,
            forum_posts: None,
        }
    }

    fn parse_state(module: &Value) -> Self {
        let string = |key: &str| text(module, key).map(str::to_owned);
        Self {
            id: id(module, "id"),
            section_id: id(module, "sectionid"),
            kind: string("module"),
            name: string("name"),
            url: string("url"),
            visible: module.get("visible").and_then(Value::as_bool),
            uservisible: module.get("uservisible").and_then(Value::as_bool),
            anchor: string("anchor"),
            ..Self::default()
        }
    }

    pub(super) fn is_kind(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }

    /// Whether the student may open it.
    pub(super) fn is_open(&self) -> bool {
        self.uservisible != Some(false)
    }

    /// Whether a course read fills in its details.
    pub(super) fn has_details(&self) -> bool {
        self.is_open()
            && self
                .kind
                .as_deref()
                .is_some_and(|kind| DETAIL_MODULES.contains(&kind))
    }

    /// Where it stands on the course page.
    pub(super) fn place(&self) -> Option<Place> {
        let id = self.id?;
        let anchor = self.anchor.clone().filter(|anchor| !anchor.is_empty());
        Some(Place {
            id,
            anchor: anchor.unwrap_or_else(|| format!("module-{id}")),
            link: self.url.clone(),
        })
    }

    /// Puts its text onto it, a forum's with the posts, within what `budget`
    /// has left; `false` when that is nothing, and it stays as it is.
    pub(super) fn describe(
        &mut self,
        body: &str,
        posts: Option<Vec<ForumPost>>,
        budget: &BodyBudget,
    ) -> bool {
        let body = match posts {
            Some(posts) => budget.forum(body, posts).map(|(intro, posts)| {
                self.forum_posts = Some(posts);
                intro
            }),
            None => budget.take(body),
        };
        let described = body.is_some();
        if described {
            self.body_html = body;
        }
        described
    }

    /// Its id, section, kind and name are there, and its link is the LMS's.
    fn is_valid(&self) -> bool {
        self.id.is_some()
            && self.section_id.is_some()
            && self.kind.is_some()
            && self.name.is_some()
            && self
                .url
                .as_deref()
                .is_none_or(|url| url.is_empty() || lms_url(url))
    }

    /// The record `LmsCourseContent` holds.
    fn into_record(self) -> Value {
        let mut record = Map::new();
        put(&mut record, "id", self.id);
        put(&mut record, "sectionid", self.section_id);
        put(&mut record, "module", self.kind);
        put(&mut record, "name", self.name.as_deref().map(decode_entities));
        put(&mut record, "url", self.url);
        put(&mut record, "visible", self.visible);
        put(&mut record, "uservisible", self.uservisible);
        put(&mut record, "anchor", self.anchor);
        put(&mut record, "modified", self.modified);
        put(&mut record, "bodyHtml", self.body_html);
        put(&mut record, "resourceUrl", self.resource_url);
        put(&mut record, "forumPosts", self.forum_posts.map(|posts| json!(posts)));
        record.into()
    }
}

/// A field a read did not get is left out, so the stored one stays.
fn put(record: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        record.insert(key.to_owned(), value.into());
    }
}

/// The files a module lists, by their path in it.
fn module_files(module: &Value) -> Vec<ContentFile> {
    list(module, "contents")
        .iter()
        .filter(|entry| text(entry, "type") == Some("file"))
        .filter_map(|entry| {
            let folder = text(entry, "filepath")
                .unwrap_or("/")
                .trim_start_matches('/');
            let name = text(entry, "filename").unwrap_or_default();
            Some(ContentFile {
                name: format!("{folder}{name}"),
                url: plain_file_url(text(entry, "fileurl")?)?,
            })
        })
        .collect()
}

/// A folder's files as the folder tree the view page showed.
pub(crate) fn folder_tree(files: &[ContentFile]) -> String {
    let mut out = String::from("<ul class=\"foldertree\">");
    for file in files {
        out.push_str("<li><a href=\"");
        escape_html(&file.url, &mut out);
        out.push_str("\">");
        escape_html(&file.name, &mut out);
        out.push_str("</a></li>");
    }
    out.push_str("</ul>");
    out
}

/// The trust boundary of `lms.course`. The modules are the inventory the
/// course's items are marked missing against, so one invalid module rejects
/// the key.
pub(crate) fn validate_course(
    course_id: u64,
    outline: CourseOutline,
) -> Result<LmsCourseContent, SchoolParseError> {
    if outline.modules.len() > MAX_ITEMS {
        return Err("LMS course exceeds the item limit".into());
    }
    for module in &outline.modules {
        if !module.is_valid() {
            return Err("LMS course outline has an invalid module".into());
        }
        let mut posts = module.forum_posts.iter().flatten();
        if !posts.all(|post| lms_url(&post.source_url)) {
            return Err("LMS forum post has an invalid discussion URL".into());
        }
    }

    Ok(LmsCourseContent {
        course_id,
        sections: outline
            .sections
            .into_iter()
            .map(OutlineSection::into_record)
            .collect(),
        modules: outline
            .modules
            .into_iter()
            .map(OutlineModule::into_record)
            .collect(),
    })
}

#[cfg(test)]
#[path = "../tests/school__moodle__outline.rs"]
mod tests;
