//! 教務Web's pages: the six student pages, the student menu that says which
//! of their addresses an account has, and the language form.

/// A compiled constant pattern, built once. `None` only if the literal is
/// invalid, which callers treat as "no match" instead of panicking.
macro_rules! regex {
    ($pattern:literal) => {{
        static PATTERN: std::sync::LazyLock<Option<regex::Regex>> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).ok());
        PATTERN.as_ref()
    }};
}

pub(crate) mod form;
mod html;
mod menu;
mod payload;
mod student_pages;

pub(crate) use menu::Menu;
pub(crate) use payload::{parse_payload, KyomuStage};
pub(crate) use student_pages::{extract_page, is_login_page};

/// The notice of a 教務Web page that says the site is under maintenance now.
pub(crate) fn maintenance_notice(html: &str) -> Option<String> {
    html::maintenance_notice(&scraper::Html::parse_document(html))
}

#[cfg(all(test, kyomu_captures))]
#[path = "../../tests/school__pages__kyomu.rs"]
mod tests;
