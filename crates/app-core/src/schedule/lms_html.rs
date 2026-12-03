//! Teacher HTML from LMS (lesson summaries, pages, labels, assignment bodies,
//! announcements) parsed once into a typed rich-text document that every
//! shell renders with its own native text: no shell parses HTML. The
//! document is flat (blocks of styled spans; tables of rows of cells), so it
//! crosses UniFFI and ts-rs as plain records.
//!
//! Only an inert subset survives: no scripts, forms, styles or Moodle's own
//! controls; links only over https; pictures become links to themselves,
//! which shells label in the UI language. Everything Core reads from that
//! text comes from the document too: where the course is in a lesson
//! schedule table, a lesson's one-line summary, whether a label is only
//! pictures, an assignment's attachments, announcements and plain text.
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::locale::ContentLanguage;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use ego_tree::{NodeId, NodeRef};
use regex::Regex;
use scraper::{Html, Node, Selector};
use unicode_normalization::UnicodeNormalization;

/// Longest source read.
const MAX_SOURCE: usize = 100_000;

/// Elements dropped with everything inside them.
const DROPPED: &str =
    "script, style, iframe, object, embed, form, input, button, textarea, select, svg";

/// Moodle's own date lines on an activity, which the app states itself.
const ACTIVITY_DATES: &str =
    r#"[data-region="activity-dates"], .activity-dates, [data-region="activity-information"]"#;

/// Elements that start and end a block of text.
const BLOCKS: [&str; 26] = [
    "p",
    "div",
    "section",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "address",
    "center",
    "figure",
    "figcaption",
    "dl",
    "dt",
    "dd",
    "details",
    "summary",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "caption",
    "tr",
    "td",
];

/// A file list item's text besides its link (Moodle's upload time) that
/// still reads as a note on the file.
const FILE_NOTE_MAX: usize = 40;

/// Characters of an announcement shown before it is opened.
const EXCERPT_MAX: usize = 140;

fn false_value(value: &bool) -> bool {
    !*value
}

/// One body of teacher text.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichDoc {
    pub blocks: Vec<RichBlock>,
}

/// A block of the document, in reading order. Lists are flat: each item
/// carries its depth and, in an ordered list, its number.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RichBlock {
    Paragraph {
        spans: Vec<RichSpan>,
    },
    /// 1 is the largest heading the text has (`h1`, `h2`), 4 the smallest.
    Heading {
        level: u32,
        spans: Vec<RichSpan>,
    },
    ListItem {
        /// 1 for a top-level item.
        depth: u32,
        /// The item's number in an ordered list; `None` in a bulleted one.
        number: Option<u32>,
        spans: Vec<RichSpan>,
    },
    Quote {
        spans: Vec<RichSpan>,
    },
    /// Preformatted text, its whitespace kept.
    Code {
        text: String,
    },
    Rule,
    Table {
        rows: Vec<RichTableRow>,
    },
    /// A list of LMS files only (Moodle's attachment lists, a folder's
    /// files), which shells show as file rows or cards.
    Files {
        files: Vec<RichFile>,
    },
    /// The start of one forum post; the blocks up to the next post are its
    /// text.
    Announcement {
        id: String,
        /// The discussion on LMS.
        #[serde(rename = "sourceUrl")]
        source_url: Option<String>,
        title: String,
        /// RFC 3339, from the post's date line.
        #[serde(rename = "postedAt")]
        posted_at: Option<String>,
        /// The start of the post's text, on one line.
        excerpt: String,
    },
}

/// A run of text with one style. A line break inside a block is `\n`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichSpan {
    /// For a picture, its description, possibly empty: shells label it.
    pub text: String,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "false_value")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub link: Option<RichLink>,
}

/// An https link. Shells open it as Core decides for the course
/// (`open_material`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichLink {
    pub url: String,
    pub kind: RichLinkKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum RichLinkKind {
    /// A web page.
    Page,
    /// An LMS file (`pluginfile.php`).
    File,
    /// A picture shown in the text; the span's text is its description.
    Image,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichTableRow {
    /// Where the row is against the lesson the course is at, in a lesson
    /// schedule table.
    pub mark: Option<RichRowMark>,
    pub cells: Vec<RichTableCell>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum RichRowMark {
    /// The lesson the course is at.
    Now,
    /// A lesson before it.
    Past,
    /// A cancelled class (休講).
    Off,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichTableCell {
    pub header: bool,
    pub colspan: u32,
    pub rowspan: u32,
    pub spans: Vec<RichSpan>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct RichFile {
    pub name: String,
    pub url: String,
    /// The list item's other text, such as its upload time.
    pub note: Option<String>,
}

/// The text as the reader asked for it and, when filtering to one language
/// changed what the reader sees, the text as LMS has it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct LocalizedRichDoc {
    pub preferred: RichDoc,
    pub original: Option<RichDoc>,
}

impl LocalizedRichDoc {
    /// Schedule tables of both documents marked against `current`.
    pub(crate) fn mark_schedule(&mut self, current: Option<u32>) {
        self.preferred.mark_schedule(current);
        if let Some(original) = &mut self.original {
            original.mark_schedule(current);
        }
    }

    /// The text as LMS has it.
    pub(crate) fn source(&self) -> &RichDoc {
        self.original.as_ref().unwrap_or(&self.preferred)
    }
}

pub(crate) fn preferred_language(workspace: &serde_json::Value) -> Option<ContentLanguage> {
    (workspace
        .pointer("/settings/lmsBilingualFilter")
        .and_then(serde_json::Value::as_bool)
        == Some(true))
    .then(|| ContentLanguage::of(workspace))
}

/// The first `max` bytes of `html`, cut at a character boundary.
fn head(html: &str, max: usize) -> &str {
    let mut end = html.len().min(max);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    &html[..end]
}

/// Teacher HTML as a document, filtered to `language` where the text marks
/// its languages; without Moodle's activity dates when asked.
pub(crate) fn project(
    html: &str,
    without_activity_dates: bool,
    language: Option<ContentLanguage>,
) -> LocalizedRichDoc {
    let page = Html::parse_fragment(head(html, MAX_SOURCE));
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
    let original = build(&page, &skip);
    let Some(language) = language else {
        return LocalizedRichDoc {
            preferred: original,
            original: None,
        };
    };
    let filtered = language_filter(&page, &skip, language.code());
    if filtered.is_empty() {
        return LocalizedRichDoc {
            preferred: original,
            original: None,
        };
    }
    skip.extend(filtered);
    let preferred = build(&page, &skip);
    LocalizedRichDoc {
        original: (original != preferred).then_some(original),
        preferred,
    }
}

/// The whole of a piece of school HTML as a document.
#[cfg(any(test, feature = "desktop-workspaces"))]
pub(crate) fn document(html: &str) -> RichDoc {
    project(html, false, None).preferred
}

/// Readable plain text from school HTML, for readers that must not receive
/// markup (the agent, an assignment workspace's brief).
#[cfg(feature = "desktop-workspaces")]
pub(crate) fn plain_text(html: &str) -> String {
    document(html).plain_text()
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

/// An absolute https URL.
fn safe_url(raw: Option<&str>) -> Option<url::Url> {
    url::Url::parse(raw?.trim())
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

/// The decoded last path segment of `url`, if any.
fn file_name(url: &url::Url) -> Option<String> {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .map(|segment| {
            percent_encoding::percent_decode_str(segment)
                .decode_utf8_lossy()
                .into_owned()
        })
        .filter(|name| !name.is_empty())
}

/// The post date Moodle prints (`2026年 4月 13日 10:00`, Japan time) as
/// RFC 3339.
fn posted_at(label: &str) -> Option<String> {
    static DATE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
}

#[derive(Clone, Copy)]
enum Context {
    Heading(u32),
    Item {
        depth: u32,
        number: Option<u32>,
        started: bool,
    },
    Quote,
    Pre,
}

struct List {
    ordered: bool,
    counter: u32,
}

struct Builder<'a> {
    skip: &'a HashSet<NodeId>,
    blocks: Vec<RichBlock>,
    line: Vec<RichSpan>,
    style: Style,
    link: Option<RichLink>,
    contexts: Vec<Context>,
    lists: Vec<List>,
    /// Forum post titles and dates, which their announcement block carries.
    taken: HashSet<NodeId>,
    /// The next text starts a span of its own: a link begins or ends, so
    /// two links to one file stay two.
    split: bool,
}

fn build(page: &Html, skip: &HashSet<NodeId>) -> RichDoc {
    let mut builder = Builder::new(skip);
    builder.children(*page.root_element());
    builder.flush();
    let mut blocks = builder.blocks;
    // Each post's excerpt, from the blocks up to the next post.
    for index in 0..blocks.len() {
        if !matches!(blocks[index], RichBlock::Announcement { .. }) {
            continue;
        }
        let end = blocks[index + 1..]
            .iter()
            .position(|block| matches!(block, RichBlock::Announcement { .. }))
            .map_or(blocks.len(), |offset| index + 1 + offset);
        let text = RichDoc {
            blocks: blocks[index + 1..end].to_vec(),
        }
        .plain_text();
        let line: String = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(EXCERPT_MAX)
            .collect();
        if let RichBlock::Announcement { excerpt, .. } = &mut blocks[index] {
            *excerpt = line;
        }
    }
    RichDoc { blocks }
}

impl<'a> Builder<'a> {
    fn new(skip: &'a HashSet<NodeId>) -> Self {
        Self {
            skip,
            blocks: Vec::new(),
            line: Vec::new(),
            style: Style::default(),
            link: None,
            contexts: Vec::new(),
            lists: Vec::new(),
            taken: HashSet::new(),
            split: false,
        }
    }

    fn children(&mut self, node: NodeRef<'_, Node>) {
        for child in node.children() {
            self.node(child);
        }
    }

    fn node(&mut self, node: NodeRef<'_, Node>) {
        if self.skip.contains(&node.id()) || self.taken.contains(&node.id()) {
            return;
        }
        match node.value() {
            Node::Text(text) => self.text(text),
            Node::Element(element) => self.element(node, element),
            Node::Comment(_) | Node::ProcessingInstruction(_) | Node::Doctype(_) => {}
            _ => self.children(node),
        }
    }

    fn element(&mut self, node: NodeRef<'_, Node>, element: &scraper::node::Element) {
        let name = element.name();
        match name {
            "br" => self.line_break(),
            "img" => self.image(element),
            "hr" => {
                self.flush();
                self.blocks.push(RichBlock::Rule);
            }
            "a" => self.anchor(node, element),
            "b" | "strong" => self.styled(node, |style| style.bold = true),
            "i" | "em" | "cite" => self.styled(node, |style| style.italic = true),
            "u" | "ins" => self.styled(node, |style| style.underline = true),
            "s" | "strike" | "del" => self.styled(node, |style| style.strike = true),
            "code" | "kbd" | "samp" | "tt" => self.styled(node, |style| style.code = true),
            "ul" | "ol" => self.list(node, element, name == "ol"),
            "li" => self.item(node),
            "blockquote" => self.within(node, Context::Quote),
            "pre" => self.within(node, Context::Pre),
            "table" => self.table(node),
            "article" => self.announcement(node, element),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<u32>().unwrap_or(2);
                self.within(node, Context::Heading(level.clamp(2, 5) - 1));
            }
            _ if BLOCKS.contains(&name) => {
                self.flush();
                self.children(node);
                self.flush();
            }
            _ => self.children(node),
        }
    }

    fn within(&mut self, node: NodeRef<'_, Node>, context: Context) {
        self.flush();
        self.contexts.push(context);
        self.children(node);
        self.flush();
        self.contexts.pop();
    }

    fn styled(&mut self, node: NodeRef<'_, Node>, set: impl Fn(&mut Style)) {
        let saved = self.style;
        set(&mut self.style);
        self.children(node);
        self.style = saved;
    }

    fn preformatted(&self) -> bool {
        self.contexts
            .iter()
            .any(|context| matches!(context, Context::Pre))
    }

    /// Whether the line so far ends a word, so a space would be a second one.
    fn at_break(&self) -> bool {
        self.line
            .last()
            .is_none_or(|span| span.text.is_empty() || span.text.ends_with([' ', '\n']))
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let style = self.style;
        let split = std::mem::take(&mut self.split);
        if let Some(last) = self.line.last_mut().filter(|last| {
            !split
                && last.link == self.link
                && last.link.as_ref().is_none_or(|link| link.kind != RichLinkKind::Image)
                && Style {
                    bold: last.bold,
                    italic: last.italic,
                    underline: last.underline,
                    strike: last.strike,
                    code: last.code,
                } == style
        }) {
            last.text.push_str(text);
            return;
        }
        self.line.push(RichSpan {
            text: text.to_owned(),
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strike: style.strike,
            code: style.code,
            link: self.link.clone(),
        });
    }

    /// HTML text: runs of ASCII whitespace are one space, none at a line's
    /// start; preformatted text is kept as it is.
    fn text(&mut self, raw: &str) {
        if self.preformatted() {
            self.push(raw);
            return;
        }
        let space = |c: char| c.is_ascii_whitespace();
        let words: Vec<&str> = raw.split(space).filter(|word| !word.is_empty()).collect();
        let mut out = String::new();
        if raw.starts_with(space) && !self.at_break() {
            out.push(' ');
        }
        out.push_str(&words.join(" "));
        if !words.is_empty() && raw.ends_with(space) {
            out.push(' ');
        }
        self.push(&out);
    }

    fn line_break(&mut self) {
        if self.preformatted() {
            self.push("\n");
            return;
        }
        if let Some(last) = self.line.last_mut() {
            let kept = last.text.trim_end_matches(' ').len();
            last.text.truncate(kept);
        }
        self.push("\n");
    }

    fn image(&mut self, element: &scraper::node::Element) {
        let Some(url) =
            safe_url(element.attr("src")).filter(|url| !url.path().contains("/theme/image.php/"))
        else {
            return;
        };
        let saved = self.link.replace(RichLink {
            url: url.into(),
            kind: RichLinkKind::Image,
        });
        let alt = element.attr("alt").unwrap_or_default().trim().to_owned();
        let style = self.style;
        self.line.push(RichSpan {
            text: alt,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strike: style.strike,
            code: style.code,
            link: self.link.clone(),
        });
        self.link = saved;
    }

    fn anchor(&mut self, node: NodeRef<'_, Node>, element: &scraper::node::Element) {
        let raw = element.attr("href").unwrap_or_default();
        let Some(url) = safe_url(Some(raw)) else {
            self.children(node);
            return;
        };
        if collapse_control(&url, raw) {
            return;
        }
        let kind = if adpt_isct::lms::is_plugin_file_url(&url) {
            RichLinkKind::File
        } else {
            RichLinkKind::Page
        };
        let saved = self.link.replace(RichLink {
            url: url.into(),
            kind,
        });
        self.split = true;
        self.children(node);
        self.link = saved;
        self.split = true;
    }

    fn list(&mut self, node: NodeRef<'_, Node>, element: &scraper::node::Element, ordered: bool) {
        self.flush();
        let start = element
            .attr("start")
            .and_then(|start| start.trim().parse::<u32>().ok())
            .filter(|_| ordered)
            .unwrap_or(1);
        self.lists.push(List {
            ordered,
            counter: start.saturating_sub(1),
        });
        let first = self.blocks.len();
        self.children(node);
        self.flush();
        let depth = self.depth();
        self.lists.pop();
        if let Some(files) = files_of(&self.blocks[first..], depth) {
            self.blocks.truncate(first);
            self.blocks.push(RichBlock::Files { files });
        }
    }

    fn depth(&self) -> u32 {
        u32::try_from(self.lists.len()).unwrap_or(u32::MAX).max(1)
    }

    fn item(&mut self, node: NodeRef<'_, Node>) {
        let depth = self.depth();
        let number = self.lists.last_mut().and_then(|list| {
            list.counter += 1;
            list.ordered.then_some(list.counter)
        });
        self.within(
            node,
            Context::Item {
                depth,
                number,
                started: false,
            },
        );
    }

    /// A forum post: its title (`h5`) and date (`time`) head it as an
    /// announcement block, its text follows.
    fn announcement(&mut self, node: NodeRef<'_, Node>, element: &scraper::node::Element) {
        self.flush();
        let first = |tag: &str| {
            node.descendants().find(|child| {
                !self.skip.contains(&child.id())
                    && matches!(child.value(), Node::Element(element) if element.name() == tag)
            })
        };
        let text_of = |found: Option<NodeRef<'_, Node>>| {
            found
                .map(|found| {
                    found
                        .descendants()
                        .filter_map(|child| child.value().as_text().map(|text| &**text))
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default()
        };
        let title = first("h5");
        let time = first("time");
        let index = self.blocks.len();
        self.blocks.push(RichBlock::Announcement {
            id: element
                .attr("id")
                .map_or_else(|| index.to_string(), str::to_owned),
            source_url: safe_url(element.attr("data-source-url")).map(Into::into),
            title: text_of(title),
            posted_at: posted_at(&text_of(time)),
            excerpt: String::new(),
        });
        self.taken.extend(title.into_iter().chain(time).map(|found| found.id()));
        self.children(node);
        self.flush();
    }

    fn table(&mut self, node: NodeRef<'_, Node>) {
        self.flush();
        let mut rows = Vec::new();
        self.rows(node, &mut rows);
        if !rows.is_empty() {
            self.blocks.push(RichBlock::Table { rows });
        }
    }

    /// The table's own rows, through its sections but not into a table
    /// nested in a cell.
    fn rows(&mut self, node: NodeRef<'_, Node>, rows: &mut Vec<RichTableRow>) {
        for child in node.children() {
            if self.skip.contains(&child.id()) {
                continue;
            }
            let Node::Element(element) = child.value() else {
                continue;
            };
            match element.name() {
                "thead" | "tbody" | "tfoot" => self.rows(child, rows),
                "tr" => {
                    let cells: Vec<RichTableCell> = child
                        .children()
                        .filter(|cell| !self.skip.contains(&cell.id()))
                        .filter_map(|cell| {
                            let Node::Element(element) = cell.value() else {
                                return None;
                            };
                            matches!(element.name(), "td" | "th")
                                .then(|| self.cell(cell, element))
                        })
                        .collect();
                    if !cells.is_empty() {
                        rows.push(RichTableRow { mark: None, cells });
                    }
                }
                _ => {}
            }
        }
    }

    fn cell(&self, node: NodeRef<'_, Node>, element: &scraper::node::Element) -> RichTableCell {
        let mut inner = Builder::new(self.skip);
        inner.children(node);
        inner.flush();
        let mut spans: Vec<RichSpan> = Vec::new();
        for block in inner.blocks {
            let more: Vec<RichSpan> = match block {
                RichBlock::Paragraph { spans }
                | RichBlock::Heading { spans, .. }
                | RichBlock::ListItem { spans, .. }
                | RichBlock::Quote { spans } => spans,
                RichBlock::Code { text } => vec![RichSpan {
                    text,
                    code: true,
                    ..RichSpan::default()
                }],
                RichBlock::Table { rows } => rows
                    .into_iter()
                    .flat_map(|row| row.cells)
                    .flat_map(|cell| {
                        let mut spans = cell.spans;
                        spans.push(RichSpan {
                            text: " ".into(),
                            ..RichSpan::default()
                        });
                        spans
                    })
                    .collect(),
                RichBlock::Files { files } => files
                    .into_iter()
                    .map(|file| RichSpan {
                        link: Some(RichLink {
                            url: file.url,
                            kind: RichLinkKind::File,
                        }),
                        text: file.name,
                        ..RichSpan::default()
                    })
                    .collect(),
                RichBlock::Rule | RichBlock::Announcement { .. } => Vec::new(),
            };
            if more.is_empty() {
                continue;
            }
            if !spans.is_empty() {
                spans.push(RichSpan {
                    text: "\n".into(),
                    ..RichSpan::default()
                });
            }
            spans.extend(more);
        }
        let span = |attribute: &str| {
            element
                .attr(attribute)
                .and_then(|value| value.trim().parse::<u32>().ok())
                .filter(|value| (1..=99).contains(value))
                .unwrap_or(1)
        };
        RichTableCell {
            header: element.name() == "th",
            colspan: span("colspan"),
            rowspan: span("rowspan"),
            spans,
        }
    }

    /// Ends the block being written: its line, trimmed, becomes a block of
    /// the innermost context, unless nothing shows.
    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.line);
        let preformatted = self.preformatted();
        if preformatted {
            let text: String = spans.iter().map(|span| span.text.as_str()).collect();
            let text = text.trim_matches('\n').trim_end().to_owned();
            if !text.trim().is_empty() {
                self.blocks.push(RichBlock::Code { text });
            }
            return;
        }
        trim_spans(&mut spans);
        if spans.is_empty() {
            return;
        }
        let block = match self.contexts.last_mut() {
            Some(Context::Heading(level)) => RichBlock::Heading {
                level: *level,
                spans,
            },
            Some(Context::Item {
                depth,
                number,
                started,
            }) if !*started => {
                *started = true;
                RichBlock::ListItem {
                    depth: *depth,
                    number: *number,
                    spans,
                }
            }
            Some(Context::Quote) => RichBlock::Quote { spans },
            _ => RichBlock::Paragraph { spans },
        };
        self.blocks.push(block);
    }
}

/// Drops whitespace at the line's ends, empty runs, and a line that shows
/// nothing.
fn trim_spans(spans: &mut Vec<RichSpan>) {
    let picture = |span: &RichSpan| {
        span.link
            .as_ref()
            .is_some_and(|link| link.kind == RichLinkKind::Image)
    };
    for line in spans.iter_mut().filter(|span| !picture(span)) {
        // A line break's neighbouring spaces.
        while line.text.contains(" \n") || line.text.contains("\n ") {
            line.text = line.text.replace(" \n", "\n").replace("\n ", "\n");
        }
    }
    while let Some(first) = spans.first_mut() {
        if picture(first) {
            break;
        }
        first.text = first.text.trim_start().to_owned();
        if first.text.is_empty() {
            spans.remove(0);
        } else {
            break;
        }
    }
    while let Some(last) = spans.last_mut() {
        if picture(last) {
            break;
        }
        last.text = last.text.trim_end().to_owned();
        if last.text.is_empty() {
            spans.pop();
        } else {
            break;
        }
    }
    spans.retain(|span| picture(span) || !span.text.is_empty());
}

/// A list whose every item is one LMS file link with at most a short note:
/// its files.
fn files_of(blocks: &[RichBlock], depth: u32) -> Option<Vec<RichFile>> {
    if blocks.is_empty() {
        return None;
    }
    blocks
        .iter()
        .map(|block| {
            let RichBlock::ListItem {
                depth: item_depth,
                spans,
                ..
            } = block
            else {
                return None;
            };
            if *item_depth != depth {
                return None;
            }
            let link = spans.iter().find_map(|span| span.link.as_ref())?;
            if link.kind != RichLinkKind::File
                || spans
                    .iter()
                    .any(|span| span.link.as_ref().is_some_and(|other| other != link))
            {
                return None;
            }
            let label: String = spans
                .iter()
                .filter(|span| span.link.is_some())
                .map(|span| span.text.as_str())
                .collect();
            let note: String = spans
                .iter()
                .filter(|span| span.link.is_none())
                .map(|span| span.text.as_str())
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if note.chars().count() > FILE_NOTE_MAX {
                return None;
            }
            let label = label.trim();
            Some(RichFile {
                name: if label.is_empty() {
                    url::Url::parse(&link.url)
                        .ok()
                        .as_ref()
                        .and_then(file_name)
                        .unwrap_or_default()
                } else {
                    label.to_owned()
                },
                url: link.url.clone(),
                note: (!note.is_empty()).then_some(note),
            })
        })
        .collect()
}

fn spans_text(spans: &[RichSpan]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

impl RichDoc {
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Every run of text, table cells included.
    fn spans(&self) -> impl Iterator<Item = &RichSpan> {
        self.blocks.iter().flat_map(|block| -> Box<dyn Iterator<Item = &RichSpan> + '_> {
            match block {
                RichBlock::Paragraph { spans }
                | RichBlock::Heading { spans, .. }
                | RichBlock::ListItem { spans, .. }
                | RichBlock::Quote { spans } => Box::new(spans.iter()),
                RichBlock::Table { rows } => Box::new(
                    rows.iter()
                        .flat_map(|row| row.cells.iter())
                        .flat_map(|cell| cell.spans.iter()),
                ),
                RichBlock::Code { .. }
                | RichBlock::Rule
                | RichBlock::Files { .. }
                | RichBlock::Announcement { .. } => Box::new(std::iter::empty()),
            }
        })
    }

    /// Each block's text: a list item with its marker, a table row by row,
    /// a file list file by file.
    fn block_lines(block: &RichBlock) -> Option<String> {
        Some(match block {
            RichBlock::Paragraph { spans }
            | RichBlock::Heading { spans, .. }
            | RichBlock::Quote { spans } => spans_text(spans),
            RichBlock::ListItem {
                depth,
                number,
                spans,
            } => format!(
                "{}{} {}",
                "  ".repeat(depth.saturating_sub(1) as usize),
                number.map_or_else(|| "-".to_owned(), |number| format!("{number}.")),
                spans_text(spans)
            ),
            RichBlock::Code { text } => text.clone(),
            RichBlock::Rule => return None,
            RichBlock::Table { rows } => rows
                .iter()
                .map(|row| {
                    row.cells
                        .iter()
                        .map(|cell| spans_text(&cell.spans).replace('\n', " "))
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            RichBlock::Files { files } => files
                .iter()
                .map(|file| match &file.note {
                    Some(note) => format!("- {} ({note})", file.name),
                    None => format!("- {}", file.name),
                })
                .collect::<Vec<_>>()
                .join("\n"),
            RichBlock::Announcement { title, .. } => title.clone(),
        })
    }

    /// The text without markup: blocks stand apart by a blank line, list
    /// items and files one per line.
    pub fn plain_text(&self) -> String {
        let listed = |block: &RichBlock| {
            matches!(
                block,
                RichBlock::ListItem { .. } | RichBlock::Files { .. }
            )
        };
        let mut out = String::new();
        let mut previous: Option<&RichBlock> = None;
        for block in &self.blocks {
            let Some(text) = Self::block_lines(block).filter(|text| !text.trim().is_empty())
            else {
                continue;
            };
            if let Some(previous) = previous {
                out.push_str(if listed(previous) && listed(block) {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            out.push_str(&text);
            previous = Some(block);
        }
        out
    }

    /// A folded lesson's one-line summary: the text's first line, without a
    /// short leading label such as "授業計画：" or "Course schedule:".
    pub(crate) fn summary(&self) -> String {
        static LABEL: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(r"^[^：:]{1,16}[：:]\s*"));
        let line = self
            .blocks
            .iter()
            .filter_map(|block| match block {
                RichBlock::ListItem { spans, .. } => Some(spans_text(spans)),
                RichBlock::Table { rows } => rows.first().map(|row| {
                    row.cells
                        .iter()
                        .map(|cell| spans_text(&cell.spans))
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
                other => Self::block_lines(other),
            })
            .flat_map(|text| {
                text.split('\n')
                    .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
                    .collect::<Vec<_>>()
            })
            .find(|line| !line.is_empty())
            .unwrap_or_default();
        match LABEL.as_ref() {
            Ok(label) => label.replace(&line, "").into_owned(),
            Err(_) => line,
        }
    }

    /// Whether the text is only LMS pictures, which shells lay out side by
    /// side instead of one block each.
    pub(crate) fn image_only(&self) -> bool {
        let picture = |span: &RichSpan| {
            span.link.as_ref().is_some_and(|link| {
                link.kind == RichLinkKind::Image
                    && url::Url::parse(&link.url)
                        .is_ok_and(|url| adpt_isct::lms::is_plugin_file_url(&url))
            })
        };
        self.blocks.iter().all(|block| {
            !matches!(
                block,
                RichBlock::Code { .. } | RichBlock::Files { .. } | RichBlock::Announcement { .. }
            )
        }) && self.spans().any(picture)
            && self
                .spans()
                .all(|span| picture(span) || span.text.trim().is_empty())
    }

    /// The LMS files the text links, once each, named by their file name.
    pub(crate) fn attachments(&self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        let links = self
            .spans()
            .filter_map(|span| {
                span.link
                    .as_ref()
                    .filter(|link| link.kind == RichLinkKind::File)
                    .map(|link| (link.url.as_str(), span.text.trim()))
            })
            .chain(self.blocks.iter().flat_map(|block| match block {
                RichBlock::Files { files } => files
                    .iter()
                    .map(|file| (file.url.as_str(), file.name.as_str()))
                    .collect(),
                _ => Vec::new(),
            }));
        for (url, label) in links {
            if found.iter().any(|(_, known)| known == url) {
                continue;
            }
            let name = url::Url::parse(url)
                .ok()
                .as_ref()
                .and_then(file_name)
                .or_else(|| (!label.is_empty()).then(|| label.to_owned()))
                .unwrap_or_else(|| "attachment".into());
            found.push((name, url.to_owned()));
        }
        found
    }

    /// Marks the rows of its lesson schedule tables against the lesson the
    /// course is at (`current`): earlier rows past, its row now, cancelled
    /// rows off. A table qualifies when at least two of its rows start a
    /// cell with a lesson number (1回目, 第2回, 3).
    pub(crate) fn mark_schedule(&mut self, current: Option<u32>) {
        static NUMBER: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(r"^(?:第\s*)?(\d{1,2})\s*(?:回目?|$)"));
        static CANCELLED: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(r"(?i)休講|cancell?ed|no class"));
        let (Some(current), Ok(number), Ok(cancelled)) =
            (current, NUMBER.as_ref(), CANCELLED.as_ref())
        else {
            return;
        };
        for block in &mut self.blocks {
            let RichBlock::Table { rows } = block else {
                continue;
            };
            let numbered: Vec<Option<u32>> = rows
                .iter()
                .map(|row| {
                    row.cells.iter().find_map(|cell| {
                        let text: String = spans_text(&cell.spans).nfkc().collect();
                        number.captures(text.trim())?.get(1)?.as_str().parse().ok()
                    })
                })
                .collect();
            if numbered.iter().flatten().count() < 2 {
                continue;
            }
            let now = numbered.iter().position(|n| *n == Some(current));
            for (index, (row, number)) in rows.iter_mut().zip(&numbered).enumerate() {
                let text: String = row.cells.iter().map(|cell| spans_text(&cell.spans)).collect();
                let off = cancelled.is_match(&text);
                let before = match now {
                    Some(now) => index < now,
                    None => number.is_some_and(|n| n < current),
                };
                row.mark = if *number == Some(current) {
                    Some(RichRowMark::Now)
                } else if off {
                    Some(RichRowMark::Off)
                } else if before && number.is_some() {
                    Some(RichRowMark::Past)
                } else {
                    None
                };
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/lms_html.rs"]
mod tests;
