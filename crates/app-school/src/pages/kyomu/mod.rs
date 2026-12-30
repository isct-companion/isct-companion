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

mod course_rows;
mod declared;
pub(crate) mod form;
mod gpa;
mod grades;
mod html;
mod login;
mod menu;
mod payload;
mod profile;
mod registrations;
mod requirements;
mod student_pages;

pub(crate) use login::is_login_page;
pub(crate) use menu::Menu;
pub(crate) use payload::accept_page;
pub(crate) use student_pages::extract_page;
#[cfg(all(test, kyomu_captures))]
use student_pages::PageRead;

/// The notice of a 教務Web page that says the site is under maintenance now.
pub(crate) fn maintenance_notice(html: &str) -> Option<String> {
    html::maintenance_notice(&scraper::Html::parse_document(html))
}

#[cfg(all(test, kyomu_captures))]
#[path = "../../tests/school__pages__kyomu.rs"]
mod tests;
