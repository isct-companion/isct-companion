//! The LMS's pages. All but `timetable` read what any Moodle serves;
//! `timetable` reads the dashboard block only this school's has. The
//! transport owns HTTP; these modules only read bounded HTML.
use app_rules::school::lms::LMS_PATH;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use std::sync::OnceLock;

mod activity;
mod course_page;
mod forum;
mod markup;
mod resource;
mod timetable;
mod work;

pub(crate) use activity::{module_body, module_page_matches};
pub(crate) use course_page::{course_page_bodies, Place};
pub(crate) use forum::{forum_discussion_links, forum_posts};
pub(crate) use resource::parse_resource_page;
pub(crate) use timetable::{
    read_timetable, timetable_filters, timetable_shape, Slot, TimetableFilters, TimetableGrid,
};
pub(crate) use work::{page_work_state, work_state, WorkKind};

fn selector(raw: &str) -> Option<Selector> {
    Selector::parse(raw).ok()
}

fn select_all<'a>(scope: ElementRef<'a>, raw: &str) -> Vec<ElementRef<'a>> {
    selector(raw)
        .map(|selector| scope.select(&selector).collect())
        .unwrap_or_default()
}

fn text_of(element: ElementRef<'_>) -> String {
    element.text().collect()
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn element_by_id<'a>(page: &'a Html, id: &str) -> Option<ElementRef<'a>> {
    page.root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
        .find(|element| element.value().id() == Some(id))
}

fn child_elements<'a>(element: ElementRef<'a>) -> impl Iterator<Item = ElementRef<'a>> {
    element.children().filter_map(ElementRef::wrap)
}

fn lms_path(rest: &str) -> String {
    format!("{LMS_PATH}{rest}")
}

/// The `M.cfg` values a transport needs from any signed-in Moodle page.
#[derive(Clone, Default)]
pub(crate) struct PageConfig {
    pub sesskey: Option<String>,
    pub language: String,
}

impl std::fmt::Debug for PageConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PageConfig")
            .field("sesskey", &self.sesskey.as_ref().map(|_| "[redacted]"))
            .field("language", &self.language)
            .finish()
    }
}

fn config_pattern(cell: &'static OnceLock<Option<Regex>>, raw: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(raw).ok()).as_ref()
}

/// Reads `sesskey` and `language` from the page's `M.cfg` script. Both are
/// leaf values in a JSON object literal, so a pattern is enough.
pub(crate) fn page_config(html: &str) -> PageConfig {
    static SESSKEY: OnceLock<Option<Regex>> = OnceLock::new();
    static LANGUAGE: OnceLock<Option<Regex>> = OnceLock::new();
    let capture = |pattern: Option<&Regex>| {
        pattern
            .and_then(|pattern| pattern.captures(html))
            .and_then(|captures| captures.get(1))
            .map(|value| value.as_str().to_string())
    };
    PageConfig {
        sesskey: capture(config_pattern(&SESSKEY, r#""sesskey":"([A-Za-z0-9]{1,64})""#)),
        language: capture(config_pattern(&LANGUAGE, r#""language":"([A-Za-z_-]{1,16})""#))
            .unwrap_or_default(),
    }
}

/// The notice of Moodle's maintenance page (`print_maintenance_message`):
/// its body is `page-maintenance-message` in the `maintenance` layout, a
/// heading says the site is under maintenance, and the administrator's
/// message, if any, is in `.maintenance_message`. Only that page counts: a
/// course or forum mentioning maintenance is an ordinary page.
pub(crate) fn maintenance_notice(html: &str) -> Option<String> {
    // Every LMS page passes here: most need no parse.
    if !html.contains("maintenance") {
        return None;
    }
    let document = Html::parse_document(html);
    let body = Selector::parse("body").ok()?;
    let body = document.select(&body).next()?;
    let maintenance = body.value().id() == Some("page-maintenance-message")
        || body
            .value()
            .classes()
            .any(|class| class == "pagelayout-maintenance");
    if !maintenance {
        return None;
    }
    let text = |css: &str| {
        let selector = Selector::parse(css).ok()?;
        let text = body
            .select(&selector)
            .next()?
            .text()
            .collect::<Vec<_>>()
            .join(" ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    };
    let notice = [text("h2"), text(".maintenance_message")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    Some(notice.chars().take(1800).collect())
}
