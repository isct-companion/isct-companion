//! The looks built into the app for the school sites
//! (`resources/site-styles`): a stylesheet written against each site's own
//! layers, and the small DOM additions it needs. They apply while the
//! device's styles switch for the site is on
//! (`SchoolPageCustomization::styles`). What the person saved for a site
//! stands in the place of its sheet or script, with later versions of the
//! app's merged in (`updated`); the form controls every site shares stay the
//! app's.

use super::SchoolPageCustomization;
use crate::lifecycle::SchoolSite;
use crate::merge::{merge_text, MergedText};
use crate::school::session::address::{
    is_login_url, GETACCESS_HOST, GETACCESS_RESOURCE_LIST, KYOMU_RETURN_PREFIX, LOGIN_SEGMENTS,
    TSUBAME_HOST, TSUBAME_SIGN_IN_PATHS,
};
use std::collections::HashMap;
use url::Url;

/// The form controls every site shares, before its own sheet and script.
const CONTROLS_CSS: &str = include_str!("../../../../../resources/site-styles/controls.css");
const CONTROLS_JS: &str = include_str!("../../../../../resources/site-styles/controls.js");

/// A site's look as the person can read and change it.
pub(crate) struct Preset {
    /// Scoped by the site's marker, `:root[data-isct-site="…"]`.
    pub(crate) css: &'static str,
    pub(crate) js: &'static str,
}

macro_rules! preset {
    ($site:literal) => {
        Preset {
            css: include_str!(concat!(
                "../../../../../resources/site-styles/",
                $site,
                ".css"
            )),
            js: include_str!(concat!(
                "../../../../../resources/site-styles/",
                $site,
                ".js"
            )),
        }
    };
}

static LMS: Preset = preset!("lms");
static KYOMU: Preset = preset!("kyomu");
static TSUBAME: Preset = preset!("tsubame");
static SCIENCE_PORTAL: Preset = preset!("science-portal");
static TOKYO_PORTAL: Preset = preset!("tokyo-portal");
static SYLLABUS: Preset = preset!("syllabus");

/// The sites the app has a look for, in the order Settings lists them.
pub(crate) const SITES: [SchoolSite; 6] = [
    SchoolSite::ScienceLms,
    SchoolSite::Kyomu,
    SchoolSite::SciencePortal,
    SchoolSite::TokyoPortal,
    SchoolSite::Tsubame,
    SchoolSite::Syllabus,
];

pub(crate) fn of_site(site: SchoolSite) -> Option<&'static Preset> {
    use SchoolSite::*;
    match site {
        ScienceLms => Some(&LMS),
        Kyomu => Some(&KYOMU),
        SciencePortal => Some(&SCIENCE_PORTAL),
        TokyoPortal => Some(&TOKYO_PORTAL),
        Tsubame => Some(&TSUBAME),
        Syllabus => Some(&SYLLABUS),
        TokyoMail | Library | StudyGuide => None,
    }
}

/// The name of a site's switch and text in the settings
/// (`siteConsents`, `customization.sites`).
pub(crate) fn settings_key(site: SchoolSite) -> Option<&'static str> {
    use SchoolSite::*;
    match site {
        ScienceLms => Some("lms"),
        Kyomu => Some("kyomu"),
        SciencePortal => Some("sciencePortal"),
        TokyoPortal => Some("tokyoPortal"),
        Tsubame => Some("tsubame"),
        Syllabus => Some("syllabus"),
        TokyoMail | Library | StudyGuide => None,
    }
}

/// The pages a site's look is written for: a host, and the one path of a
/// host other applications share.
const PAGES: [(&str, Option<&str>, SchoolSite); 6] = [
    ("lms.s.isct.ac.jp", None, SchoolSite::ScienceLms),
    ("kyomu0.gakumu.titech.ac.jp", None, SchoolSite::Kyomu),
    (TSUBAME_HOST, None, SchoolSite::Tsubame),
    ("isct.ex-tic.com", None, SchoolSite::SciencePortal),
    ("syllabus.s.isct.ac.jp", None, SchoolSite::Syllabus),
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
/// have an `auth` segment (isct.ex-tic.com) or are not the page styled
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

/// The person's text for a site's sheet or script (`contracts::SiteText`)
/// with what the app changed since they wrote it merged in line by line.
/// `text` is empty when that leaves the app's own; `conflicts` counts the
/// places both changed, which stay the person's.
pub(crate) fn updated(own: &serde_json::Value, preset: &str) -> MergedText {
    let part = |name: &str| own[name].as_str().unwrap_or_default();
    let mut merged = if part("text").is_empty() {
        MergedText {
            text: String::new(),
            conflicts: 0,
        }
    } else {
        merge_text(part("base"), part("text"), preset)
    };
    if merged.text == crate::merge::lf(preset) {
        merged.text.clear();
    }
    merged
}

/// The stylesheets and the script `site`'s pages take: the shared controls,
/// then what the person saved or else the app's own.
fn look(site: SchoolSite, own: &SchoolPageCustomization) -> Option<([String; 2], String)> {
    let preset = of_site(site)?;
    let or = |own: &str, preset: &str| if own.is_empty() { preset } else { own }.to_owned();
    // One scope, so a site's script can use the shared helpers.
    let script = format!(
        "(()=>{{{CONTROLS_JS}\n{}\n}})()",
        or(&own.javascript, preset.js)
    );
    Some(([CONTROLS_CSS.to_owned(), or(&own.css, preset.css)], script))
}

/// The scripts every school view and popup runs at the start of each
/// document, before the page's own scripts and its first paint
/// (`SchoolBrowser::set_look`), for the sites whose styles switch is on.
///
/// The first marks the page with its site (`[data-isct-site="kyomu"]`, which
/// the CSS scopes its rules with) and puts the site's stylesheets in at
/// once. They stay the root's last children, after the page's own sheets,
/// so they win the same ties as when they came after the page had loaded.
/// A page that writes itself anew (`document.open`) runs the scripts
/// again in the same document, where the last run's observer lives on: the
/// new one ends it, or the two would move their sheets past each other
/// forever and hang the page.
///
/// Each site's script is a script of its own, so a mistake in the one a
/// person wrote stops only that one. It runs once the page has loaded and
/// its own load handlers have run, as before: the sites' scripts look at
/// what the pages build as they load.
pub(super) fn document_scripts(
    customizations: &HashMap<SchoolSite, SchoolPageCustomization>,
) -> Vec<String> {
    let looks: Vec<_> = SITES
        .iter()
        .filter_map(|site| {
            let own = customizations
                .get(site)
                .filter(|own| own.styles == Some(true))?;
            let (sheets, script) = look(*site, own)?;
            Some((*site, sheets, script))
        })
        .collect();
    if looks.is_empty() {
        return Vec::new();
    }
    let site = page_site_js();
    // By marker; a map in key order, so the same looks give the same script.
    let sheets: serde_json::Map<_, _> = looks
        .iter()
        .map(|(site, sheets, _)| {
            (
                json(site).trim_matches('"').to_owned(),
                serde_json::json!(sheets),
            )
        })
        .collect();
    let mut scripts = vec![format!(
        r#"(()=>{{const site={site};const sheets={sheets}[site];if(!sheets)return;const d=document;const styles=sheets.map(css=>{{const s=d.createElement("style");s.textContent=css;return s}});const keep=()=>{{const r=d.documentElement;if(!r)return;r.dataset.isctSite=site;watch.observe(r,{{childList:true}});if(r.lastElementChild!==styles[styles.length-1])r.append(...styles)}};const watch=new MutationObserver(keep),key=Symbol.for("isct.look");d[key]?.disconnect();d[key]=watch;watch.observe(d,{{childList:true}});keep()}})()"#,
        sheets = json(&sheets),
    )];
    scripts.extend(looks.into_iter().map(|(page, _, script)| {
        format!(
            "(()=>{{if({site}!=={page})return;const run=()=>{{{script}\n}};addEventListener(\"load\",()=>setTimeout(run),{{once:true}})}})()",
            page = json(&page),
        )
    }));
    scripts
}

#[cfg(test)]
#[path = "../../tests/school__browser__presets.rs"]
mod tests;
