//! The looks built into the app for the school sites
//! (`resources/site-styles`): a stylesheet written against each site's own
//! layers, and the small DOM additions it needs. They apply while the
//! device's styles switch for the site is on
//! (`SchoolPageCustomization::styles`). What the person saved for a site
//! stands in the place of its sheet or script, with later versions of the
//! app's merged in (`updated`); the form controls every site shares stay the
//! app's.

use super::policy::is_login_url;
use super::SchoolPageCustomization;
use crate::lifecycle::SchoolSite;
use crate::merge::{merge_text, MergedText};
use url::Url;

/// The form controls every site shares, before its own sheet and script.
const CONTROLS_CSS: &str = include_str!("../../../../resources/site-styles/controls.css");
const CONTROLS_JS: &str = include_str!("../../../../resources/site-styles/controls.js");

/// A site's look as the person can read and change it.
pub(crate) struct Preset {
    /// Scoped by the site's marker, `:root[data-isct-site="…"]`.
    pub(crate) css: &'static str,
    pub(crate) js: &'static str,
}

macro_rules! preset {
    ($site:literal) => {
        Preset {
            css: include_str!(concat!("../../../../resources/site-styles/", $site, ".css")),
            js: include_str!(concat!("../../../../resources/site-styles/", $site, ".js")),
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

/// The site whose look the page at `url` takes: only the pages it was
/// written for. The sign-in pages stay as the school made them, and so do a
/// site's other hosts (the old T2SCHOLA beside the LMS) and the other pages
/// of the Tokyo Tech portal's host, which are other applications.
pub(super) fn site_of_page(url: &Url) -> Option<SchoolSite> {
    if url.scheme() != "https" || is_login_url(url) {
        return None;
    }
    match url.host_str()? {
        "lms.s.isct.ac.jp" => Some(SchoolSite::ScienceLms),
        "kyomu0.gakumu.titech.ac.jp" => Some(SchoolSite::Kyomu),
        "portal.t4.gsic.titech.ac.jp" => Some(SchoolSite::Tsubame),
        "isct.ex-tic.com" => Some(SchoolSite::SciencePortal),
        "syllabus.s.isct.ac.jp" => Some(SchoolSite::Syllabus),
        "portal.nap.gsic.titech.ac.jp" if url.path() == "/GetAccess/ResourceList" => {
            Some(SchoolSite::TokyoPortal)
        }
        _ => None,
    }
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
    if merged.text == preset.replace("\r\n", "\n") {
        merged.text.clear();
    }
    merged
}

/// The stylesheets and the script `site`'s pages take: the shared controls,
/// then what the person saved or else the app's own.
pub(super) fn look(
    site: SchoolSite,
    own: &SchoolPageCustomization,
) -> Option<([String; 2], String)> {
    let preset = of_site(site)?;
    let or = |own: &str, preset: &str| if own.is_empty() { preset } else { own }.to_owned();
    // One scope, so a site's script can use the shared helpers.
    let script = format!(
        "(()=>{{{CONTROLS_JS}\n{}\n}})()",
        or(&own.javascript, preset.js)
    );
    Some(([CONTROLS_CSS.to_owned(), or(&own.css, preset.css)], script))
}

#[cfg(test)]
#[path = "../tests/school_browser__presets.rs"]
mod tests;
