//! The looks built into the app for the school sites
//! (`resources/site-styles`): a stylesheet written against each site's own
//! layers, and the small DOM additions it needs. They apply while the
//! device's styles switch for the site is on
//! (`SchoolPageCustomization::styles`). What the person saved for a site
//! stands in the place of its sheet or script, with later versions of the
//! app's merged in (`updated`); the form controls every site shares stay the
//! app's.

use crate::session::address::{
    is_login_url, GETACCESS_HOST, GETACCESS_RESOURCE_LIST, KYOMU_RETURN_PREFIX, LOGIN_SEGMENTS,
    TSUBAME_HOST, TSUBAME_SIGN_IN_PATHS,
};
use app_infra::web_view::{self, Look};
use app_rules::school::addresses::{EXTIC_HOST, KYOMU_HOST, LMS_HOST, SYLLABUS_HOST};
use app_rules::school::styles::{of_site, SITES};
use app_rules::school::{site::SchoolSite, styles::SchoolPageCustomization};
use std::collections::HashMap;
use url::Url;

/// The form controls every site shares, before its own sheet and script.
const CONTROLS_CSS: &str = include_str!("../../../../resources/site-styles/controls.css");
const CONTROLS_JS: &str = include_str!("../../../../resources/site-styles/controls.js");

/// The pages a site's look is written for: a host, and the one path of a
/// host other applications share.
const PAGES: [(&str, Option<&str>, SchoolSite); 6] = [
    (LMS_HOST, None, SchoolSite::ScienceLms),
    (KYOMU_HOST, None, SchoolSite::Kyomu),
    (TSUBAME_HOST, None, SchoolSite::Tsubame),
    (EXTIC_HOST, None, SchoolSite::SciencePortal),
    (SYLLABUS_HOST, None, SchoolSite::Syllabus),
    (
        GETACCESS_HOST,
        Some(GETACCESS_RESOURCE_LIST),
        SchoolSite::TokyoPortal,
    ),
];

/// The site whose look the page at `url` takes: only the pages it was
/// written for. The sign-in pages stay as the school made them, and so do a
/// site's other hosts (the old T2SCHOLA beside the LMS) and the other pages
/// of the Tokyo Tech portal's host, which are other applications.
///
/// `page_site_js` makes the same choice inside the page.
pub(super) fn site_of_page(url: &Url) -> Option<SchoolSite> {
    if url.scheme() != "https" || is_login_url(url) {
        return None;
    }
    let host = url.host_str()?;
    PAGES
        .iter()
        .find(|(page_host, path, _)| {
            *page_host == host && path.is_none_or(|path| url.path() == path)
        })
        .map(|(_, _, site)| *site)
}

/// `site_of_page` for the document a script runs in, as a JS expression
/// giving the site's marker, or `""`: from the same tables, before the page
/// exists. Of `is_login_url` it needs the login segments and
/// `signed_out_site`: a styled host's identity-provider sign-in steps all
/// have an `auth` segment (Extic) or are not the page styled
/// (GetAccess). Frames keep the school's look, as they did when Core styled
/// a loaded page.
fn page_site_js() -> String {
    format!(
        r#"(u=>{{if(u.protocol!=="https:"||window.top!==window)return"";const p=u.pathname,q=p.split(";")[0];if(p.split("/").slice(1).some(s=>{login}.includes(s)))return"";if(u.hostname==={tsubame}&&{tsubame_paths}.includes(q.replace(/\/+$/,"")))return"";if(u.hostname==={getaccess}&&q==={list}&&[...u.searchParams].some(([k,v])=>k.toLowerCase()==="returnurl"&&v.toLowerCase().startsWith({prefix})))return"";for(const[h,path,site]of {pages})if(u.hostname===h&&(path===null||p===path))return site;return""}})(new URL(location.href))"#,
        login = json(&LOGIN_SEGMENTS),
        tsubame = json(&TSUBAME_HOST),
        tsubame_paths = json(&TSUBAME_SIGN_IN_PATHS),
        getaccess = json(&GETACCESS_HOST),
        list = json(&GETACCESS_RESOURCE_LIST),
        prefix = json(&KYOMU_RETURN_PREFIX),
        pages = json(&PAGES),
    )
}

fn json<T: serde::Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

/// What `site`'s pages take: the shared controls, then what the person saved
/// or else the app's own.
fn look(site: SchoolSite, own: &SchoolPageCustomization) -> Option<Look> {
    let preset = of_site(site)?;
    let or = |own: &str, preset: &str| if own.is_empty() { preset } else { own }.to_owned();
    // One scope, so a site's script can use the shared helpers.
    let script = format!(
        "(()=>{{{CONTROLS_JS}\n{}\n}})()",
        or(&own.javascript, preset.js)
    );
    Some(Look {
        // The marker the CSS scopes its rules with (`[data-isct-site="kyomu"]`).
        site: json(&site).trim_matches('"').to_owned(),
        sheets: vec![CONTROLS_CSS.to_owned(), or(&own.css, preset.css)],
        script,
    })
}

/// The scripts every school view and popup runs at the start of each document
/// (`web_view::document_scripts`), for the sites whose styles switch is on.
pub(super) fn document_scripts(
    customizations: &HashMap<SchoolSite, SchoolPageCustomization>,
) -> Vec<String> {
    let looks = SITES.iter().filter_map(|site| {
        let own = customizations
            .get(site)
            .filter(|own| own.styles == Some(true))?;
        look(*site, own)
    });
    web_view::document_scripts(&page_site_js(), "isctSite", looks.collect())
}

#[cfg(test)]
#[path = "../tests/school__browser__presets.rs"]
mod tests;
