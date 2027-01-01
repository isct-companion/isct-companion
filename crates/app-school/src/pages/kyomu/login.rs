//! A sign-in form served in place of a student page.
use super::html::{closest, is, select};
use app_rules::school::kyomu::HOST;
use scraper::Html;

/// Whether a page the school answered at `url` is a sign-in form: a form
/// that posts to a login action, or one holding a password field, served
/// by 教務Web or the identity providers it sends people to. A 200 answer
/// can be one; whoever reads 教務 treats it as the session gone.
pub(crate) fn is_login_page(url: &url::Url, html: &str) -> bool {
    login_document(url, &Html::parse_document(html))
}

fn login_document(url: &url::Url, document: &Html) -> bool {
    let host = url.host_str().unwrap_or("");
    let known_login_host =
        [HOST, "portal.titech.ac.jp", "rp.nap.gsic.titech.ac.jp"].contains(&host);
    if url.scheme() != "https" || !known_login_host {
        return false;
    }
    let root = document.root_element();
    select(root, "form").into_iter().any(|form| {
        form.attr("action")
            .is_some_and(|action| action.to_lowercase().contains("login"))
    }) || select(root, "input").into_iter().any(|input| {
        input
            .attr("type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("password"))
            && closest(input, |element| is(element, "form")).is_some()
    })
}
