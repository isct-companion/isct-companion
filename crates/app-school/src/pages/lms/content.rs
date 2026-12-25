//! What a course page and an activity page show, read with the school session
//! cookie: the teacher's text, forum posts and one's own work. These are the
//! Rust ports of the DOM reading the injected LMS script used to do.
use super::{child_elements, config_pattern, lms_path, select_all, text_of};
use app_rules::school::lms::{id_of, is_lms_origin, ForumPost};
use ego_tree::{NodeId, NodeRef};
use regex::Regex;
use scraper::{ElementRef, Html, Node};
use serde_json::{json, Value};
use std::{borrow::Cow, collections::HashSet, sync::OnceLock};
use url::Url;

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn element_by_id<'a>(page: &'a Html, id: &str) -> Option<ElementRef<'a>> {
    page.root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
        .find(|element| element.value().id() == Some(id))
}

fn login_form(page: &Html) -> bool {
    let root = page.root_element();
    !select_all(root, "input[type=password]").is_empty()
        || select_all(root, "form[action]").iter().any(|form| {
            form.value()
                .attr("action")
                .is_some_and(|action| action.to_ascii_lowercase().contains("login"))
        })
}

// ---------------------------------------------------------------------------
// Faithful re-serialization of a subtree, with URLs made absolute.

const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn escape(raw: &str, attribute: bool, out: &mut String) {
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            other => out.push(other),
        }
    }
}

struct Writer<'u> {
    base: &'u Url,
    skip: HashSet<NodeId>,
}

impl Writer<'_> {
    fn inner(&self, node: NodeRef<'_, Node>) -> String {
        let mut out = String::new();
        for child in node.children() {
            self.node(child, &mut out);
        }
        out
    }

    fn outer(&self, node: NodeRef<'_, Node>) -> String {
        let mut out = String::new();
        self.node(node, &mut out);
        out
    }

    fn node(&self, node: NodeRef<'_, Node>, out: &mut String) {
        match node.value() {
            Node::Text(text) => escape(text, false, out),
            Node::Element(element) => {
                if self.skip.contains(&node.id()) {
                    return;
                }
                let name = element.name();
                out.push('<');
                out.push_str(name);
                for (attribute, value) in element.attrs() {
                    let value = if matches!(attribute, "href" | "src") {
                        // A URL that cannot be resolved is dropped, as before.
                        match self.base.join(value) {
                            Ok(url) => Cow::Owned(url.to_string()),
                            Err(_) => continue,
                        }
                    } else {
                        Cow::Borrowed(value)
                    };
                    out.push(' ');
                    out.push_str(attribute);
                    out.push_str("=\"");
                    escape(&value, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&name) {
                    return;
                }
                for child in node.children() {
                    self.node(child, out);
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Node::Comment(_) | Node::Doctype(_) | Node::ProcessingInstruction(_) => {}
            _ => {
                for child in node.children() {
                    self.node(child, out);
                }
            }
        }
    }

    /// Text, an image or a link survives the skipped parts.
    fn meaningful(&self, node: NodeRef<'_, Node>) -> bool {
        node.children().any(|child| match child.value() {
            Node::Text(text) => !text.trim().is_empty(),
            Node::Element(element) => {
                !self.skip.contains(&child.id())
                    && (element.name() == "img"
                        || (element.name() == "a" && element.attr("href").is_some())
                        || self.meaningful(child))
            }
            _ => false,
        })
    }
}

// ---------------------------------------------------------------------------
// Course page: teacher content around activities and in section summaries.

/// Bodies read from `course/view.php`, keyed by section id and cmid.
#[derive(Clone, Debug, Default)]
pub(crate) struct CoursePageBodies {
    pub sections: Vec<(u64, String)>,
    pub modules: Vec<(u64, String)>,
}

/// Theme chrome inside a copied node: controls, hidden helpers, same-page
/// anchors and theme icons.
fn chrome(root: ElementRef<'_>, base: &Url) -> HashSet<NodeId> {
    let mut skip = HashSet::new();
    for element in root.descendants().skip(1).filter_map(ElementRef::wrap) {
        let value = element.value();
        let name = value.name();
        if matches!(
            name,
            "script" | "style" | "input" | "button" | "label" | "form"
        ) || value.attr("aria-hidden") == Some("true")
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
        let writer = Writer {
            base: page_url,
            skip,
        };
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
                format!(
                    "section-{}",
                    section.get("number").and_then(Value::as_i64).unwrap_or(0)
                )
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
                        matches!(
                            ancestor.value().name(),
                            "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                        )
                    });
                skip.insert(heading.map_or(element.id(), |heading| heading.id()));
            }
        }
        let writer = Writer {
            base: page_url,
            skip,
        };
        if writer.meaningful(*node) {
            bodies.sections.push((id, writer.inner(*node)));
        }
    }
    bodies
}

// ---------------------------------------------------------------------------
// Activity pages (`mod/*/view.php`).

/// The page is the activity `cmid` and not a sign-in form.
pub(crate) fn module_page_matches(html: &str, cmid: u64) -> bool {
    let page = Html::parse_document(html);
    let class = format!("cmid-{cmid}");
    !login_form(&page)
        && select_all(page.root_element(), "body")
            .first()
            .is_some_and(|body| body.value().classes().any(|name| name == class))
}

/// The description and module content an activity page shows, as the
/// injected reader collected them (`#intro` plus the folder tree or page box).
pub(crate) fn module_body(html: &str, page_url: &Url, module: &str) -> String {
    let page = Html::parse_document(html);
    let nodes = match module {
        "folder" => "#intro, .foldertree",
        "page" => "#intro, .generalbox",
        _ => "#intro",
    };
    let writer = Writer {
        base: page_url,
        skip: HashSet::new(),
    };
    select_all(page.root_element(), nodes)
        .into_iter()
        .map(|node| writer.inner(*node))
        .collect::<Vec<_>>()
        .join("\n")
}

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

/// One's own work as an assignment or quiz page shows it, in the raw
/// `assignStatus` row shape: `{cmid, submission, grade, acceptsSubmission}`; the
/// page does not say whether files are how it is handed in (`takesFiles`).
pub(crate) fn page_assign_state(html: &str, cmid: u64, module: &str) -> Option<Value> {
    if !module_page_matches(html, cmid) {
        return None;
    }
    let page = Html::parse_document(html);
    let root = page.root_element();
    match module {
        "assign" => {
            // Read through the classes Moodle puts on the status table cells.
            let table = *select_all(root, ".submissionstatustable").first()?;
            let has = |name: &str| !select_all(table, &format!("td.{name}")).is_empty();
            let submission = if has("submissiongraded") {
                "graded"
            } else if has("submissionstatussubmitted") {
                "submitted"
            } else {
                "open"
            };
            // Released feedback leads with the grade as plain text; without a
            // grade the first row is the grader or a comment, both markup.
            let grade = select_all(root, ".feedback .feedbacktable table tr td")
                .first()
                .filter(|cell| child_elements(**cell).next().is_none())
                .map(|cell| collapse_whitespace(&text_of(*cell)))
                .filter(|text| !text.is_empty() && text != "-");
            // The add/edit button shows only while Moodle takes work from
            // this student: before the cut-off date, late or not.
            let accepts = !select_all(
                root,
                r#"[href*="action=editsubmission"], input[name="action"][value="editsubmission"]"#,
            )
            .is_empty();
            Some(
                json!({"cmid": cmid, "submission": submission, "grade": grade,
                "acceptsSubmission": accepts}),
            )
        }
        "quiz" => {
            // The attempt box is always on the quiz view page.
            select_all(root, ".quizattempt").first()?;
            // A finished attempt adds completion rows to its summary table,
            // independent of the interface language.
            let finished = select_all(root, "table.quizreviewsummary")
                .into_iter()
                .any(|table| select_all(table, "tr").len() >= 3);
            static PAIR: OnceLock<Option<Regex>> = OnceLock::new();
            let pair = config_pattern(&PAIR, r"(\d[\d.,]*)\s*/\s*(\d[\d.,]*)");
            let grade = finished
                .then(|| {
                    select_all(root, "#feedback h3")
                        .into_iter()
                        .find_map(|heading| {
                            let text = text_of(heading);
                            let captures = pair?.captures(&text)?;
                            Some(format!("{} / {}", &captures[1], &captures[2]))
                        })
                })
                .flatten();
            let submission = if grade.is_some() {
                "graded"
            } else if finished {
                "submitted"
            } else {
                "open"
            };
            Some(json!({"cmid": cmid, "submission": submission, "grade": grade}))
        }
        _ => None,
    }
}
