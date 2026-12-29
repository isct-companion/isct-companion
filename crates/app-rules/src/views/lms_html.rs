//! Teacher HTML from LMS as a bounded, inert subset every shell can render.
//! This is the only place it is made safe: the shells show what Core gives
//! and lay it out their own way. No scripts, forms or styles; links only over
//! https, those to LMS files marked `lmsFile`. A picture stays only when it is
//! an LMS attachment, always inside the link it opens, so every `img` a shell
//! meets is a course file it loads through Core. Also what Core reads from
//! that HTML for a lesson: its one-line summary and where the course is in a
//! lesson schedule table.
use crate::text::locale::ContentLanguage;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use ego_tree::{NodeId, NodeRef};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use unicode_normalization::UnicodeNormalization;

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

/// Elements `lms_blocks` never cuts: a list cut in two restarts its numbers, a
/// table loses its columns.
const WHOLE: [&str; 3] = ["ul", "ol", "table"];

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
pub struct LmsTextVariants {
    pub preferred: String,
    /// Present when filtering changed what the reader sees.
    pub original: Option<String>,
}

/// A piece of safe LMS text for a shell whose text view holds no pictures.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LmsBlock {
    Text {
        html: String,
    },
    Picture {
        /// The LMS attachment Core loads it from.
        source: String,
        /// What it opens: the link the teacher put it in, else itself.
        opens: String,
        /// Its alternative text, or its file name.
        name: String,
        /// The size the teacher gave it, when the text says.
        width: Option<u32>,
        height: Option<u32>,
    },
}

pub(crate) fn preferred_language(workspace: &serde_json::Value) -> Option<ContentLanguage> {
    (workspace
        .pointer("/settings/lmsBilingualFilter")
        .and_then(serde_json::Value::as_bool)
        == Some(true))
    .then(|| ContentLanguage::of(workspace))
}

pub(crate) fn project_html(
    html: &str,
    without_activity_dates: bool,
    language: Option<ContentLanguage>,
) -> LmsTextVariants {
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
        return LmsTextVariants {
            preferred: original,
            original: None,
        };
    };
    let filtered = language_filter(&page, &skip, language.code());
    if filtered.is_empty() {
        return LmsTextVariants {
            preferred: original,
            original: None,
        };
    }
    skip.extend(filtered);
    let preferred = render(&skip);
    LmsTextVariants {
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

fn language_filter(page: &Html, dropped: &HashSet<NodeId>, preferred: &str) -> HashSet<NodeId> {
    let root = page.root_element();
    // An absent parent entry means the parent was removed by sanitization.
    let mut context = HashMap::from([(root.id(), None)]);
    let mut opposite = Vec::new();
    let mut preferred_ancestors = HashSet::new();
    for node in root.descendants() {
        if dropped.contains(&node.id()) {
            continue;
        }
        let Some(mut effective) = node
            .parent()
            .and_then(|parent| context.get(&parent.id()).copied())
        else {
            continue;
        };
        if let Node::Element(tag) = node.value() {
            effective = lang(tag).or(effective);
        }
        context.insert(node.id(), effective);
        match effective {
            Some(code) if code != preferred => opposite.push(node.id()),
            Some(_) => {
                let visible = match node.value() {
                    Node::Text(text) => !text.trim().is_empty(),
                    Node::Element(tag) if tag.name() == "a" => safe_url(tag.attr("href")).is_some(),
                    Node::Element(tag) => picture_url(tag).is_some(),
                    _ => false,
                };
                if visible {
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
    if preferred_ancestors.is_empty() {
        return HashSet::new();
    }
    opposite
        .into_iter()
        .filter(|node| !preferred_ancestors.contains(node))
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
    let (Ok(number), Ok(tables), Ok(row_selector)) =
        (NUMBER.as_ref(), Selector::parse("table"), Selector::parse("tr"))
    else {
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

/// The lines of text a section shows, blank ones left out.
fn text_lines(page: &Html) -> Vec<String> {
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
    let mut text = String::new();
    lines(*page.root_element(), &mut text);
    text.split('\n')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// Whether a section's text is a template nobody filled in: every line is a
/// dash or a short label with at most a dash after it ("授業計画：-"), and it
/// holds no picture or other media.
pub(crate) fn unfilled_template(html: &str) -> bool {
    static BLANK: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"^(?:[^：:]{1,16}[：:]\s*)?[-‐–—―－]*$"));
    const MEDIA: [&str; 7] = ["img", "video", "audio", "iframe", "object", "embed", "svg"];
    let page = Html::parse_fragment(html);
    let media = page.root_element().descendants().any(|node| {
        node.value()
            .as_element()
            .is_some_and(|element| MEDIA.contains(&element.name()))
    });
    !media
        && BLANK
            .as_ref()
            .is_ok_and(|blank| text_lines(&page).iter().all(|line| blank.is_match(line)))
}

/// A folded lesson's one-line summary: the first line of the section text,
/// without a short leading label such as "授業計画：" or "Course schedule:".
pub(crate) fn lesson_summary(html: &str) -> String {
    static LABEL: LazyLock<Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"^[^：:]{1,16}[：:]\s*"));
    let page = Html::parse_fragment(head(html, 20_000));
    let line = text_lines(&page).into_iter().next().unwrap_or_default();
    match LABEL.as_ref() {
        Ok(label) => label.replace(&line, "").into_owned(),
        Err(_) => line,
    }
}

fn safe_url(raw: Option<&str>) -> Option<url::Url> {
    url::Url::parse(raw?)
        .ok()
        .filter(|url| url.scheme() == "https")
}

/// The address of a picture LMS serves as an attachment. Pictures of the LMS
/// theme and of other sites are none: reading a course asks no other site.
fn picture_url(element: &scraper::node::Element) -> Option<url::Url> {
    (element.name() == "img")
        .then(|| safe_url(element.attr("src")))
        .flatten()
        .filter(crate::school::lms::is_plugin_file_url)
}

/// A picture's alternative text, or its file name: it is a link, which needs
/// words.
fn picture_name(element: &scraper::node::Element, url: &url::Url) -> String {
    element
        .attr("alt")
        .map(str::trim)
        .filter(|alt| !alt.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| crate::school::lms::file_name(url))
}

/// A size in whole pixels, as HTML's `width` and `height` give it.
fn pixels(element: &scraper::node::Element, side: &str) -> Option<u32> {
    let size = element.attr(side)?.trim();
    let size = size.strip_suffix("px").unwrap_or(size);
    size.parse().ok().filter(|size| (1..=10_000).contains(size))
}

fn link_around(node: NodeRef<'_, Node>) -> Option<url::Url> {
    node.ancestors()
        .filter_map(ElementRef::wrap)
        .find(|element| element.value().name() == "a")
        .and_then(|link| safe_url(link.value().attr("href")))
}

/// Whether safe HTML shows pictures and no words.
pub(crate) fn pictures_only(html: &str) -> bool {
    html.contains("<img")
        && Html::parse_fragment(html)
            .root_element()
            .text()
            .all(|text| text.trim().is_empty())
}

/// Safe HTML cut at its pictures, in reading order. A picture in a list or a
/// table follows it.
pub fn lms_blocks(html: &str) -> Vec<LmsBlock> {
    if !html.contains("<img") {
        return vec![LmsBlock::Text { html: html.to_owned() }];
    }
    let mut cut = Cut::default();
    for child in Html::parse_fragment(html).root_element().children() {
        cut.node(child);
    }
    cut.end_text();
    cut.blocks
}

#[derive(Default)]
struct Cut {
    blocks: Vec<LmsBlock>,
    /// The text since the last picture, and whether it has words.
    text: String,
    words: bool,
    /// The elements around the place reached: name and start tag.
    open: Vec<(String, String)>,
    /// How many of them are `WHOLE`, and the pictures waiting for their end.
    whole: usize,
    held: Vec<LmsBlock>,
}

impl Cut {
    fn node(&mut self, node: NodeRef<'_, Node>) {
        match node.value() {
            Node::Text(text) => {
                self.words |= !text.trim().is_empty();
                escape(text, false, &mut self.text);
            }
            Node::Element(element) if element.name() == "img" => {
                let Some(url) = picture_url(element) else {
                    return;
                };
                self.held.push(LmsBlock::Picture {
                    opens: link_around(node).as_ref().unwrap_or(&url).to_string(),
                    name: picture_name(element, &url),
                    width: pixels(element, "width"),
                    height: pixels(element, "height"),
                    source: url.into(),
                });
                self.place_held();
            }
            Node::Element(element) => {
                let name = element.name();
                let mut tag = format!("<{name}");
                for (attribute, value) in element.attrs() {
                    tag.push_str(&format!(" {attribute}=\""));
                    escape(value, true, &mut tag);
                    tag.push('"');
                }
                tag.push('>');
                self.text.push_str(&tag);
                if VOID.contains(&name) {
                    return;
                }
                let whole = usize::from(WHOLE.contains(&name));
                self.whole += whole;
                self.open.push((name.to_owned(), tag));
                for child in node.children() {
                    self.node(child);
                }
                self.close();
                self.whole -= whole;
                self.place_held();
            }
            _ => {}
        }
    }

    /// Puts the waiting pictures here, unless the text cannot be cut here.
    fn place_held(&mut self) {
        if self.whole > 0 || self.held.is_empty() {
            return;
        }
        let open = self.end_text();
        self.blocks.append(&mut self.held);
        for (_, tag) in &open {
            self.text.push_str(tag);
        }
        self.open = open;
    }

    /// Ends the innermost element. One that held only a picture goes, so it
    /// leaves no empty line; a list's or a table's parts stay.
    fn close(&mut self) -> Option<(String, String)> {
        let (name, tag) = self.open.pop()?;
        if self.whole == 0 && self.text.ends_with(&tag) {
            self.text.truncate(self.text.len() - tag.len());
        } else {
            self.text.push_str(&format!("</{name}>"));
        }
        Some((name, tag))
    }

    /// Ends the text here; answers the elements that go on after it.
    fn end_text(&mut self) -> Vec<(String, String)> {
        let mut open = Vec::with_capacity(self.open.len());
        while let Some(element) = self.close() {
            open.push(element);
        }
        open.reverse();
        let html = std::mem::take(&mut self.text);
        if std::mem::take(&mut self.words) {
            self.blocks.push(LmsBlock::Text { html });
        }
        open
    }
}

/// Moodle's expand/collapse controls inside cached section markup.
fn collapse_control(url: &url::Url, raw: &str) -> bool {
    crate::school::lms::is_lms_origin(url)
        && url.path().ends_with("/course/view.php")
        && (raw.ends_with('#')
            || url
                .fragment()
                .is_some_and(|hash| hash.starts_with("coursecontentcollapse")))
}

/// A link's address, and `lmsFile` when it is a file LMS serves: the shells
/// show such a link as that file (a card, a ZIP's files) and any other as a
/// link, whatever its name ends in.
fn link_to(url: &url::Url, out: &mut String) {
    out.push_str(" href=\"");
    escape(url.as_str(), true, out);
    out.push('"');
    if crate::school::lms::is_plugin_file_url(url) {
        out.push_str(" class=\"lmsFile\"");
    }
}

/// A picture inside the link it opens: the teacher's around it, else one to
/// the picture itself.
fn write_picture(
    node: NodeRef<'_, Node>,
    element: &scraper::node::Element,
    url: &url::Url,
    out: &mut String,
) {
    let alone = link_around(node).is_none();
    if alone {
        out.push_str("<a");
        link_to(url, out);
        out.push('>');
    }
    out.push_str("<img src=\"");
    escape(url.as_str(), true, out);
    out.push_str("\" alt=\"");
    escape(&picture_name(element, url), true, out);
    out.push('"');
    for side in ["width", "height"] {
        if let Some(size) = pixels(element, side) {
            out.push_str(&format!(" {side}=\"{size}\""));
        }
    }
    out.push('>');
    if alone {
        out.push_str("</a>");
    }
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
            if let Some(url) = picture_url(element) {
                write_picture(node, element, &url, out);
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
                    link_to(&url, out);
                }
            }
            if let Some(lang) = lang(element) {
                out.push_str(" lang=\"");
                out.push_str(lang);
                out.push('"');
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
#[path = "../tests/views__lms_html.rs"]
mod tests;
