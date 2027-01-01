//! What an activity page (`mod/*/view.php`) shows: which activity it is and
//! its description.
use super::{markup::Writer, select_all};
use scraper::Html;
use std::collections::HashSet;
use url::Url;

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

fn login_form(page: &Html) -> bool {
    let root = page.root_element();
    !select_all(root, "input[type=password]").is_empty()
        || select_all(root, "form[action]").iter().any(|form| {
            form.value()
                .attr("action")
                .is_some_and(|action| action.to_ascii_lowercase().contains("login"))
        })
}
