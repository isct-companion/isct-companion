//! What a course page shows around its activities and in its section
//! summaries, read with the school session cookie: the teacher's text. This and
//! the readers of the activity pages are the Rust ports of the DOM reading the
//! injected LMS script used to do.
use super::{element_by_id, markup::Writer, select_all};
use ego_tree::NodeId;
use scraper::{ElementRef, Html};
use std::collections::HashSet;
use url::Url;

/// Where a section or an activity stands on the course page. Its identity
/// comes from Moodle's API state, never from theme classes.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub id: u64,
    /// The `id` of its element.
    pub anchor: String,
    /// The activity's own page.
    pub link: Option<String>,
}

/// Bodies read from `course/view.php`, keyed by section id and cmid.
#[derive(Clone, Debug, Default)]
pub(crate) struct CoursePageBodies {
    pub sections: Vec<(u64, String)>,
    pub modules: Vec<(u64, String)>,
}

/// The teacher's text of each of `modules` and `sections` that has some.
pub(crate) fn course_page_bodies(
    html: &str,
    page_url: &Url,
    modules: impl Iterator<Item = Place>,
    sections: impl Iterator<Item = Place>,
) -> CoursePageBodies {
    let page = Html::parse_document(html);
    let body = |place: Place, text: fn(ElementRef<'_>, &Url, &Place) -> Option<String>| {
        let node = element_by_id(&page, &place.anchor)?;
        Some((place.id, text(node, page_url, &place)?))
    };
    CoursePageBodies {
        modules: modules
            .filter_map(|place| body(place, activity_text))
            .collect(),
        sections: sections
            .filter_map(|place| body(place, section_summary))
            .collect(),
    }
}

/// What the teacher wrote around an activity's row.
fn activity_text(node: ElementRef<'_>, page_url: &Url, place: &Place) -> Option<String> {
    let mut skip = chrome(node, page_url);
    // The activity's own link is the material row itself.
    let own = place
        .link
        .as_deref()
        .and_then(|raw| page_url.join(raw).ok());
    if let Some(own) = own {
        for link in select_all(node, "a[href]") {
            let target = link.value().attr("href");
            if target.and_then(|raw| page_url.join(raw).ok()).as_ref() == Some(&own) {
                skip.insert(link.id());
            }
        }
    }
    text_left(node, page_url, skip)
}

/// A section without its complete activities and section navigation; what
/// remains is the teacher's summary, including text, tables and attachments.
fn section_summary(node: ElementRef<'_>, page_url: &Url, _: &Place) -> Option<String> {
    let mut skip = chrome(node, page_url);
    for element in node.descendants().skip(1).filter_map(ElementRef::wrap) {
        if is_activity(element) {
            skip.insert(element.id());
        }
        if links_to_section(element, page_url) {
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
    text_left(node, page_url, skip)
}

fn text_left(node: ElementRef<'_>, base: &Url, skip: HashSet<NodeId>) -> Option<String> {
    let writer = Writer { base, skip };
    writer.meaningful(*node).then(|| writer.inner(*node))
}

/// `id="module-<cmid>"`.
fn is_activity(element: ElementRef<'_>) -> bool {
    let id = element.value().id();
    id.and_then(|id| id.strip_prefix("module-"))
        .is_some_and(|cmid| !cmid.is_empty() && cmid.bytes().all(|b| b.is_ascii_digit()))
}

fn links_to_section(element: ElementRef<'_>, page_url: &Url) -> bool {
    let value = element.value();
    value.name() == "a"
        && page_url
            .join(value.attr("href").unwrap_or(page_url.as_str()))
            .is_ok_and(|url| url.path().ends_with("/course/section.php"))
}

/// Theme chrome inside a copied node: controls, hidden helpers, same-page
/// anchors and theme icons.
fn chrome(root: ElementRef<'_>, base: &Url) -> HashSet<NodeId> {
    root.descendants()
        .skip(1)
        .filter_map(ElementRef::wrap)
        .filter(|element| is_chrome(*element, base))
        .map(|element| element.id())
        .collect()
}

fn is_chrome(element: ElementRef<'_>, base: &Url) -> bool {
    let value = element.value();
    let target = |attribute: &str| value.attr(attribute).and_then(|raw| base.join(raw).ok());
    match value.name() {
        _ if value.attr("aria-hidden") == Some("true") => true,
        "script" | "style" | "input" | "button" | "label" | "form" => true,
        "a" => target("href").is_some_and(|url| {
            url.path() == base.path() && url.query() == base.query() && url.fragment().is_some()
        }),
        "img" => target("src").is_some_and(|url| url.as_str().contains("/theme/image.php/")),
        _ => false,
    }
}
