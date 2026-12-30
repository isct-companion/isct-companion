//! What a course page shows around its activities and in its section
//! summaries, read with the school session cookie: the teacher's text. This and
//! the readers of the activity pages are the Rust ports of the DOM reading the
//! injected LMS script used to do.
use super::{element_by_id, markup::Writer, select_all};
use app_rules::school::lms::id_of;
use ego_tree::NodeId;
use scraper::{ElementRef, Html};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

/// Bodies read from `course/view.php`, keyed by section id and cmid.
#[derive(Clone, Debug, Default)]
pub(crate) struct CoursePageBodies {
    pub sections: Vec<(u64, String)>,
    pub modules: Vec<(u64, String)>,
}

/// Port of the course-content reader: activity identity comes from Moodle's
/// API state (`cm[].anchor`, `section[].anchor`), never from theme classes.
pub(crate) fn course_page_bodies(html: &str, page_url: &Url, state: &Value) -> CoursePageBodies {
    let page = Html::parse_document(html);
    let mut bodies = CoursePageBodies::default();
    let list = |key: &str| {
        state
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    for cm in list("cm") {
        let Some(id) = id_of(cm.get("id")) else {
            continue;
        };
        let anchor = cm
            .get("anchor")
            .and_then(Value::as_str)
            .filter(|anchor| !anchor.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("module-{id}"));
        let Some(node) = element_by_id(&page, &anchor) else {
            continue;
        };
        let mut skip = chrome(node, page_url);
        // The activity's own link is the material row itself.
        if let Some(own) = cm
            .get("url")
            .and_then(Value::as_str)
            .and_then(|raw| page_url.join(raw).ok())
        {
            for link in select_all(node, "a[href]") {
                if link
                    .value()
                    .attr("href")
                    .and_then(|raw| page_url.join(raw).ok())
                    .is_some_and(|url| url == own)
                {
                    skip.insert(link.id());
                }
            }
        }
        let writer = Writer { base: page_url, skip };
        if writer.meaningful(*node) {
            bodies.modules.push((id, writer.inner(*node)));
        }
    }
    for section in list("section") {
        let Some(id) = id_of(section.get("id")) else {
            continue;
        };
        let anchor = section
            .get("anchor")
            .and_then(Value::as_str)
            .filter(|anchor| !anchor.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!("section-{}", section.get("number").and_then(Value::as_i64).unwrap_or(0))
            });
        let Some(node) = element_by_id(&page, &anchor) else {
            continue;
        };
        let mut skip = chrome(node, page_url);
        // Strip complete activities and section navigation; what remains is
        // the teacher's summary, including text, tables and attachments.
        for element in node.descendants().skip(1).filter_map(ElementRef::wrap) {
            let value = element.value();
            if value.id().is_some_and(|id| {
                id.strip_prefix("module-")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            }) {
                skip.insert(element.id());
            }
            if value.name() == "a"
                && page_url
                    .join(value.attr("href").unwrap_or(page_url.as_str()))
                    .is_ok_and(|url| url.path().ends_with("/course/section.php"))
            {
                let heading = element
                    .ancestors()
                    .take_while(|ancestor| ancestor.id() != node.id())
                    .filter_map(ElementRef::wrap)
                    .find(|ancestor| {
                        matches!(ancestor.value().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                    });
                skip.insert(heading.map_or(element.id(), |heading| heading.id()));
            }
        }
        let writer = Writer { base: page_url, skip };
        if writer.meaningful(*node) {
            bodies.sections.push((id, writer.inner(*node)));
        }
    }
    bodies
}

/// Theme chrome inside a copied node: controls, hidden helpers, same-page
/// anchors and theme icons.
fn chrome(root: ElementRef<'_>, base: &Url) -> HashSet<NodeId> {
    let mut skip = HashSet::new();
    for element in root.descendants().skip(1).filter_map(ElementRef::wrap) {
        let value = element.value();
        let name = value.name();
        if matches!(name, "script" | "style" | "input" | "button" | "label" | "form")
            || value.attr("aria-hidden") == Some("true")
        {
            skip.insert(element.id());
            continue;
        }
        if name == "a" {
            if let Some(target) = value.attr("href").and_then(|raw| base.join(raw).ok()) {
                if target.path() == base.path()
                    && target.query() == base.query()
                    && target.fragment().is_some()
                {
                    skip.insert(element.id());
                }
            }
        }
        if name == "img"
            && value
                .attr("src")
                .and_then(|raw| base.join(raw).ok())
                .is_some_and(|url| url.as_str().contains("/theme/image.php/"))
        {
            skip.insert(element.id());
        }
    }
    skip
}
