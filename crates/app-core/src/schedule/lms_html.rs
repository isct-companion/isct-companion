//! Teacher HTML from LMS as a bounded, inert subset every shell can render:
//! the rules of the desktop's `safeContent` (`features/lms/content.ts`), so
//! desktop and mobile show the same text. No scripts, forms or styles; links
//! only over https; images become links to themselves. Also what Core reads
//! from that HTML for a lesson: its one-line summary, whether a label is only
//! pictures, and where the course is in a lesson schedule table.
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::locale::ContentLanguage;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use ego_tree::{NodeId, NodeRef};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use unicode_normalization::UnicodeNormalization;

/// Longest source read, as on desktop.
const MAX_SOURCE: usize = 100_000;

/// Elements kept as they are; any other element gives way to its children.
const KEPT: [&str; 30] = [
    "article",
    "time",
    "p",
    "div",
    "span",
    "br",
    "b",
    "strong",
    "i",
    "em",
    "u",
    "s",
    "ul",
    "ol",
    "li",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "pre",
    "code",
    "blockquote",
    "h2",
    "h3",
    "h4",
    "h5",
    "hr",
    "a",
];

/// Elements dropped with everything inside them.
const DROPPED: &str =
    "script, style, iframe, object, embed, form, input, button, textarea, select, svg";

/// Moodle's own date lines on an activity, which the app states itself.
const ACTIVITY_DATES: &str =
    r#"[data-region="activity-dates"], .activity-dates, [data-region="activity-information"]"#;

const VOID: [&str; 2] = ["br", "hr"];

/// The first `max` bytes of `html`, cut at a character boundary.
fn head(html: &str, max: usize) -> &str {
    let mut end = html.len().min(max);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    &html[..end]
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LocalizedLmsHtml {
    pub preferred: String,
    /// Present when filtering changed what the reader sees.
    pub original: Option<String>,
}

pub(crate) fn preferred_language(workspace: &serde_json::Value) -> Option<ContentLanguage> {
    (workspace
        .pointer("/settings/lmsBilingualFilter")
        .and_then(serde_json::Value::as_bool)
        == Some(true))
    .then(|| ContentLanguage::of(workspace))
}

#[cfg(test)]
pub(crate) fn safe_html(html: &str, without_activity_dates: bool) -> String {
    project_html(html, without_activity_dates, None).preferred
}

pub(crate) fn project_html(
    html: &str,
    without_activity_dates: bool,
    language: Option<ContentLanguage>,
) -> LocalizedLmsHtml {
    let source = head(html, MAX_SOURCE);
    let page = Html::parse_fragment(source);
    let mut skip: HashSet<NodeId> = HashSet::new();
    let selectors = [
        Some(DROPPED),
        without_activity_dates.then_some(ACTIVITY_DATES),
    ];
    for raw in selectors.into_iter().flatten() {
        if let Ok(selector) = Selector::parse(raw) {
            skip.extend(page.select(&selector).map(|element| element.id()));
        }
    }
    let render = |skip: &HashSet<_>| {
        let mut out = String::with_capacity(source.len());
        for child in page.root_element().children() {
            write(child, skip, &HashMap::new(), &mut out);
        }
        out.trim().to_owned()
    };
    let original = render(&skip);
    let Some(language) = language else {
        return LocalizedLmsHtml {
            preferred: original,
            original: None,
        };
    };
    let filtered = language_filter(&page, &skip, language.code());
    if filtered.is_empty() {
        return LocalizedLmsHtml {
            preferred: original,
            original: None,
        };
    }
    skip.extend(filtered);
    let preferred = render(&skip);
    LocalizedLmsHtml {
        original: (original != preferred).then_some(original),
        preferred,
    }
}

fn lang(element: &scraper::node::Element) -> Option<&'static str> {
    let primary = element.attr("lang")?.trim().split('-').next()?;
    if primary.eq_ignore_ascii_case("ja") {
        return Some("ja");
    }
    if primary.eq_ignore_ascii_case("en") {
        return Some("en");
    }
    None
}

/// Each forum post can stand on its own in the reader. Elsewhere the whole
/// fragment is one document. A nested marker overrides its enclosing one.
fn language_filter(page: &Html, dropped: &HashSet<NodeId>, preferred: &str) -> HashSet<NodeId> {
    let root = page.root_element();
    // An absent parent entry means the parent was removed by sanitization.
    let mut context = HashMap::from([(root.id(), (None, root.id()))]);
    let mut opposite = Vec::new();
    let mut preferred_groups = HashSet::new();
    let mut preferred_ancestors = HashSet::new();
    for node in root.descendants() {
        if dropped.contains(&node.id()) {
            continue;
        }
        let Some((mut effective, mut group)) = node
            .parent()
            .and_then(|parent| context.get(&parent.id()).copied())
        else {
            continue;
        };
        if let Node::Element(tag) = node.value() {
            effective = lang(tag).or(effective);
            if tag.name() == "article" {
                group = node.id();
            }
        }
        context.insert(node.id(), (effective, group));
        match effective {
            Some(code) if code != preferred => opposite.push((node.id(), group)),
            Some(_) => {
                let visible = match node.value() {
                    Node::Text(text) => !text.trim().is_empty(),
                    Node::Element(tag) if matches!(tag.name(), "img" | "a") => {
                        safe_url(tag.attr(if tag.name() == "img" { "src" } else { "href" }))
                            .is_some()
                    }
                    _ => false,
                };
                if visible {
                    preferred_groups.insert(group);
                    for element in std::iter::once(node).chain(node.ancestors()) {
                        if !preferred_ancestors.insert(element.id()) {
                            break;
                        }
                    }
                }
            }
            None => {}
        }
    }
    opposite
        .into_iter()
        .filter_map(|(node, group)| {
            (preferred_groups.contains(&group) && !preferred_ancestors.contains(&node))
                .then_some(node)
        })
        .collect()
}

/// Safe HTML with the rows of its lesson schedule tables marked against the
/// lesson the course is at (`current`): earlier rows `lmsRowPast`, its row
/// `lmsRowNow`, cancelled rows `lmsRowOff`. A table qualifies when at least
/// two of its rows start a cell with a lesson number (1回目, 第2回, 3).
pub(crate) fn mark_schedule(html: &str, current: Option<u32>) -> String {
    let Some(current) = current.filter(|_| html.contains("<table")) else {
        return html.to_owned();
    };
    let page = Html::parse_fragment(html);
    let marks = schedule_marks(&page, current);
    if marks.is_empty() {
        return html.to_owned();
    }
    let mut out = String::with_capacity(html.len() + 32 * marks.len());
    for child in page.root_element().children() {
        write(child, &HashSet::new(), &marks, &mut out);
    }
    out.trim().to_owned()
}

/// The lesson schedule tables of a page: each table with at least two rows
/// that start a cell with a lesson number (1回目, 第2回, 3), as its rows and
/// the number each row gives.
fn schedule_tables(page: &Html) -> Vec<Vec<(ElementRef<'_>, Option<u32>)>> {
    static NUMBER: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"^(?:第\s*)?(\d{1,2})\s*(?:回目?|$)"));
    let (Ok(number), Ok(tables), Ok(row_selector)) = (
        NUMBER.as_ref(),
        Selector::parse("table"),
        Selector::parse("tr"),
    ) else {
        return Vec::new();
    };
    let row_number = |row: &ElementRef| {
        row.children()
            .filter_map(ElementRef::wrap)
            .filter(|cell| matches!(cell.value().name(), "td" | "th"))
            .find_map(|cell| {
                let text: String = cell.text().collect::<String>().nfkc().collect();
                number
                    .captures(text.trim())?
                    .get(1)?
                    .as_str()
                    .parse::<u32>()
                    .ok()
            })
    };
    page.select(&tables)
        .map(|table| {
            table
                .select(&row_selector)
                .map(|row| (row, row_number(&row)))
                .collect::<Vec<_>>()
        })
        .filter(|rows| rows.iter().filter(|(_, n)| n.is_some()).count() >= 2)
        .collect()
}

/// Whether a schedule row says its class does not take place.
fn cancelled_row(row: &ElementRef) -> bool {
    static CANCELLED: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"(?i)休講|cancell?ed|no class"));
    CANCELLED
        .as_ref()
        .is_ok_and(|cancelled| cancelled.is_match(&row.text().collect::<String>()))
}

fn schedule_marks(page: &Html, current: u32) -> HashMap<NodeId, String> {
    let mut marks = HashMap::new();
    for rows in schedule_tables(page) {
        let now = rows.iter().position(|(_, n)| *n == Some(current));
        for (index, (row, number)) in rows.iter().enumerate() {
            let off = cancelled_row(row);
            let before = match now {
                Some(now) => index < now,
                None => number.is_some_and(|n| n < current),
            };
            let mut classes = Vec::new();
            if off {
                classes.push("lmsRowOff");
            }
            if *number == Some(current) {
                classes.push("lmsRowNow");
            } else if before && (number.is_some() || off) {
                classes.push("lmsRowPast");
            }
            if !classes.is_empty() {
                marks.insert(row.id(), classes.join(" "));
            }
        }
    }
    marks
}

/// The days a page's lesson schedule tables give their lessons, as
/// (lesson number, month, day): the first date written in each numbered row
/// (10/16, 10月16日, 2026/10/16), on best effort. A row that says its class
/// is cancelled gives none.
pub(crate) fn schedule_dates(html: &str) -> Vec<(u32, u32, u32)> {
    static DATE: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"(?:\d{4}\s*[/年.\-]\s*)?(\d{1,2})\s*[/月]\s*(\d{1,2})"));
    let Some(date) = DATE.as_ref().ok().filter(|_| html.contains("<table")) else {
        return Vec::new();
    };
    let page = Html::parse_fragment(html);
    let mut dates = Vec::new();
    for rows in schedule_tables(&page) {
        for (row, number) in rows {
            let Some(number) = number.filter(|_| !cancelled_row(&row)) else {
                continue;
            };
            let text: String = row.text().collect::<String>().nfkc().collect();
            let day = date.captures_iter(&text).find_map(|found| {
                let month: u32 = found.get(1)?.as_str().parse().ok()?;
                let day: u32 = found.get(2)?.as_str().parse().ok()?;
                ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((month, day))
            });
            if let Some((month, day)) = day {
                dates.push((number, month, day));
            }
        }
    }
    dates
}

/// A folded lesson's one-line summary: the first line of the section text,
/// without a short leading label such as "授業計画：" or "Course schedule:".
pub(crate) fn lesson_summary(html: &str) -> String {
    static LABEL: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"^[^：:]{1,16}[：:]\s*"));
    const BLOCKS: [&str; 11] = [
        "p", "div", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "br",
    ];
    fn lines(node: NodeRef<'_, Node>, out: &mut String) {
        match node.value() {
            Node::Text(text) => out.push_str(text),
            Node::Element(element) if matches!(element.name(), "script" | "style") => {}
            Node::Element(element) => {
                for child in node.children() {
                    lines(child, out);
                }
                if BLOCKS.contains(&element.name()) {
                    out.push('\n');
                }
            }
            _ => {
                for child in node.children() {
                    lines(child, out);
                }
            }
        }
    }
    let page = Html::parse_fragment(head(html, 20_000));
    let mut text = String::new();
    lines(*page.root_element(), &mut text);
    let line = text
        .split('\n')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    match LABEL.as_ref() {
        Ok(label) => label.replace(&line, "").into_owned(),
        Err(_) => line,
    }
}

/// Whether a label shows only LMS pictures, which shells lay out side by
/// side instead of one block each.
pub(crate) fn image_only(html: &str) -> bool {
    let page = Html::parse_fragment(head(html, MAX_SOURCE));
    let Ok(images) = Selector::parse("img") else {
        return false;
    };
    page.select(&images).any(|image| {
        image
            .attr("src")
            .is_some_and(|src| src.contains("/pluginfile.php/"))
    }) && page
        .root_element()
        .text()
        .all(|text| text.trim().is_empty())
}

/// An absolute https URL, as desktop's `safeUrl` accepts.
fn safe_url(raw: Option<&str>) -> Option<url::Url> {
    url::Url::parse(raw?)
        .ok()
        .filter(|url| url.scheme() == "https")
}

/// Moodle's expand/collapse controls inside cached section markup.
fn collapse_control(url: &url::Url, raw: &str) -> bool {
    adpt_isct::lms::is_lms_origin(url)
        && url.path().ends_with("/course/view.php")
        && (raw.ends_with('#')
            || url
                .fragment()
                .is_some_and(|hash| hash.starts_with("coursecontentcollapse")))
}

fn write(
    node: NodeRef<'_, Node>,
    skip: &HashSet<NodeId>,
    marks: &HashMap<NodeId, String>,
    out: &mut String,
) {
    if skip.contains(&node.id()) {
        return;
    }
    match node.value() {
        Node::Text(text) => escape(text, false, out),
        Node::Element(element) => {
            let name = element.name();
            if name == "img" {
                if let Some(url) = safe_url(element.attr("src"))
                    .filter(|url| !url.path().contains("/theme/image.php/"))
                {
                    out.push_str("<a href=\"");
                    escape(url.as_str(), true, out);
                    out.push_str("\">");
                    escape(
                        element
                            .attr("alt")
                            .filter(|alt| !alt.is_empty())
                            .unwrap_or("画像"),
                        false,
                        out,
                    );
                    out.push_str("</a>");
                }
                return;
            }
            if !KEPT.contains(&name) {
                for child in node.children() {
                    write(child, skip, marks, out);
                }
                return;
            }
            out.push('<');
            out.push_str(name);
            if name == "a" {
                let raw = element.attr("href").unwrap_or_default();
                if let Some(url) = safe_url(Some(raw)) {
                    if collapse_control(&url, raw) {
                        out.truncate(out.len() - 2);
                        return;
                    }
                    out.push_str(" href=\"");
                    escape(url.as_str(), true, out);
                    out.push('"');
                }
            }
            if let Some(lang) = lang(element) {
                out.push_str(" lang=\"");
                out.push_str(lang);
                out.push('"');
            }
            if name == "article" {
                if let Some(id) = element.attr("id") {
                    out.push_str(" id=\"");
                    escape(id, true, out);
                    out.push('"');
                }
                if let Some(source) = safe_url(element.attr("data-source-url")) {
                    out.push_str(" data-source-url=\"");
                    escape(source.as_str(), true, out);
                    out.push('"');
                }
            }
            if let Some(classes) = marks.get(&node.id()) {
                out.push_str(" class=\"");
                out.push_str(classes);
                out.push('"');
            }
            for attribute in ["colspan", "rowspan"] {
                if let Some(value) = element.attr(attribute).filter(|value| {
                    (1..=2).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
                }) {
                    out.push(' ');
                    out.push_str(attribute);
                    out.push_str("=\"");
                    out.push_str(value);
                    out.push('"');
                }
            }
            out.push('>');
            if VOID.contains(&name) {
                return;
            }
            for child in node.children() {
                write(child, skip, marks, out);
            }
            out.push_str("</");
            out.push_str(name);
            out.push('>');
        }
        Node::Comment(_) | Node::ProcessingInstruction(_) | Node::Doctype(_) => {}
        _ => {
            for child in node.children() {
                write(child, skip, marks, out);
            }
        }
    }
}

fn escape(raw: &str, attribute: bool, out: &mut String) {
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
#[path = "../tests/lms_html.rs"]
mod tests;
