//! `lms.course`: a course's outline of sections and modules, and the details
//! a read puts onto it.
use super::{
    fields::{decode_fields, flag},
    links::{escape_html, non_empty_html, plain_file_url},
};
use crate::pages::SchoolParseError;
use app_rules::school::lms::{id_of, lms_url, LmsCourseContent};
use serde_json::{json, Value};

/// Every activity kind whose details a course read fills in.
pub(crate) const DETAIL_MODULES: [&str; 6] =
    ["resource", "folder", "url", "page", "forum", "assign"];
const MAX_ITEMS: usize = 5_000;

/// A downloadable file listed by `core_course_get_contents`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContentFile {
    pub(crate) name: String,
    pub(crate) url: String,
}

/// What the token transport keeps about a module beyond the stored state.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModuleInfo {
    pub(crate) module: String,
    pub(crate) uservisible: bool,
    pub(crate) files: Vec<ContentFile>,
    /// The newest `timemodified` of its contents; 0 when it lists none
    /// (assignments, forums), so its details cannot be known unchanged.
    pub(crate) modified: i64,
}

/// `core_course_get_contents` as the stored course state: the same
/// `{section, cm}` outline the course-format state gave, with section
/// summaries and on-page descriptions as `bodyHtml`, and the file or link
/// of resources and URLs as `resourceUrl`.
pub(crate) fn structure_from_contents(contents: &Value) -> Option<(Value, Vec<(u64, ModuleInfo)>)> {
    let sections = contents.as_array()?;
    let mut section_rows = Vec::new();
    let mut cms = Vec::new();
    let mut modules = Vec::new();
    for section in sections {
        let section_id = id_of(section.get("id"))?;
        let number = section.get("section").and_then(Value::as_i64).unwrap_or(0);
        let mut row = json!({
            "id": section_id,
            "number": number,
            "title": section.get("name").and_then(Value::as_str).unwrap_or(""),
            "visible": flag(section.get("visible"), true) && flag(section.get("uservisible"), true),
            "anchor": format!("section-{number}"),
        });
        if let Some(body) = non_empty_html(section.get("summary").and_then(Value::as_str)) {
            row["bodyHtml"] = body.into();
        }
        section_rows.push(row);
        for module in section
            .get("modules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(cmid) = id_of(module.get("id")) else {
                continue;
            };
            let kind = module.get("modname").and_then(Value::as_str).unwrap_or("");
            let name = module.get("name").and_then(Value::as_str).unwrap_or("");
            let uservisible = flag(module.get("uservisible"), true);
            let entries: Vec<&Value> = module
                .get("contents")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .collect();
            let files: Vec<ContentFile> = entries
                .iter()
                .filter(|entry| entry.get("type").and_then(Value::as_str) == Some("file"))
                .filter_map(|entry| {
                    let url = plain_file_url(entry.get("fileurl")?.as_str()?)?;
                    let path = entry
                        .get("filepath")
                        .and_then(Value::as_str)
                        .unwrap_or("/")
                        .trim_start_matches('/');
                    let file = entry.get("filename").and_then(Value::as_str).unwrap_or("");
                    Some(ContentFile {
                        name: format!("{path}{file}"),
                        url,
                    })
                })
                .collect();
            let modified = entries
                .iter()
                .filter_map(|entry| entry.get("timemodified").and_then(Value::as_i64))
                .max()
                .unwrap_or(0);
            let mut cm = json!({
                "id": cmid,
                "name": name,
                "module": kind,
                "sectionid": section_id,
                "visible": flag(module.get("visible"), true),
                "uservisible": uservisible,
                "anchor": format!("module-{cmid}"),
            });
            if let Some(url) = module.get("url").and_then(Value::as_str) {
                cm["url"] = url.into();
            }
            if modified > 0 {
                cm["modified"] = modified.into();
            }
            if let Some(body) = non_empty_html(module.get("description").and_then(Value::as_str)) {
                cm["bodyHtml"] = body.into();
            }
            let resource = match kind {
                "resource" => files.first().map(|file| file.url.clone()),
                // A URL module's single entry is the link itself.
                "url" => entries
                    .iter()
                    .find(|entry| entry.get("type").and_then(Value::as_str) == Some("url"))
                    .and_then(|entry| entry.get("fileurl").and_then(Value::as_str))
                    .map(|raw| plain_file_url(raw).unwrap_or_else(|| raw.to_string())),
                _ => None,
            };
            if let Some(resource) = resource {
                cm["resourceUrl"] = resource.into();
            }
            cms.push(cm);
            modules.push((
                cmid,
                ModuleInfo {
                    module: kind.to_string(),
                    uservisible,
                    files,
                    modified,
                },
            ));
        }
    }
    Some((json!({"section": section_rows, "cm": cms}), modules))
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

fn entry_mut<'v>(state: &'v mut Value, list: &str, id: u64) -> Option<&'v mut Value> {
    state
        .get_mut(list)
        .and_then(Value::as_array_mut)
        .and_then(|entries| {
            entries
                .iter_mut()
                .find(|entry| id_of(entry.get("id")) == Some(id))
        })
}

/// Writes `key` onto the entry `id` of the outline's `list` (`cm`, `section`).
pub(super) fn set_detail(state: &mut Value, list: &str, id: u64, key: &str, value: Value) {
    if let Some(entry) = entry_mut(state, list, id) {
        entry[key] = value;
    }
}

/// Removes `key` from the entry `id`, so the stored value stays.
pub(super) fn remove_detail(state: &mut Value, list: &str, id: u64, key: &str) {
    if let Some(entry) = entry_mut(state, list, id).and_then(Value::as_object_mut) {
        entry.remove(key);
    }
}

/// The trust boundary of `lms.course`: the outline `{section, cm}` of one
/// course. Its modules are the inventory the course's items are marked
/// missing against, so one invalid module rejects the key.
pub(crate) fn validate_course(
    course_id: u64,
    state: Value,
) -> Result<LmsCourseContent, SchoolParseError> {
    let listed = state
        .get("cm")
        .and_then(Value::as_array)
        .ok_or("LMS course outline has no module list")?;
    if listed.len() > MAX_ITEMS {
        return Err("LMS course exceeds the item limit".into());
    }
    let mut modules = Vec::with_capacity(listed.len());
    for cm in listed {
        if !valid_cm(cm) {
            return Err("LMS course outline has an invalid module".into());
        }
        if let Some(posts) = cm.get("forumPosts") {
            let posts = posts.as_array().ok_or("invalid LMS forum post list")?;
            if !posts
                .iter()
                .all(|post| post["sourceUrl"].as_str().is_some_and(lms_url))
            {
                return Err("LMS forum post has an invalid discussion URL".into());
            }
        }
        let mut cm = cm.clone();
        decode_fields(&mut cm, &["name"]);
        modules.push(cm);
    }
    let mut sections = state
        .get("section")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for section in &mut sections {
        decode_fields(section, &["title"]);
        if let Some(id) = id_of(section.get("id")) {
            section["id"] = json!(id);
        }
    }
    Ok(LmsCourseContent { course_id, sections, modules })
}

fn valid_cm(cm: &Value) -> bool {
    id_of(cm.get("id")).is_some()
        && id_of(cm.get("sectionid")).is_some()
        && cm.get("module").and_then(Value::as_str).is_some()
        && cm.get("name").and_then(Value::as_str).is_some()
        && !cm
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.is_empty() && !lms_url(url))
}
