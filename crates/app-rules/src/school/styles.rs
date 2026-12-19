//! The looks built into the app for the school sites
//! (`resources/site-styles`), the settings they are kept under, and what the
//! person's own text for one becomes when the app's changes. Putting a look
//! into a page is the school browser's.

use crate::school::site::SchoolSite;
use crate::text::merge::{lf, merge_text, MergedText};

/// A site's look as the person can read and change it.
pub struct Preset {
    /// Scoped by the site's marker, `:root[data-isct-site="…"]`.
    pub css: &'static str,
    pub js: &'static str,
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
pub const SITES: [SchoolSite; 6] = [
    SchoolSite::ScienceLms,
    SchoolSite::Kyomu,
    SchoolSite::SciencePortal,
    SchoolSite::TokyoPortal,
    SchoolSite::Tsubame,
    SchoolSite::Syllabus,
];

pub fn of_site(site: SchoolSite) -> Option<&'static Preset> {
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
pub fn settings_key(site: SchoolSite) -> Option<&'static str> {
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

/// The person's text for a site's sheet or script (`contracts::SiteText`)
/// with what the app changed since they wrote it merged in line by line.
/// `text` is empty when that leaves the app's own; `conflicts` counts the
/// places both changed, which stay the person's.
pub fn updated(own: &serde_json::Value, preset: &str) -> MergedText {
    let part = |name: &str| own[name].as_str().unwrap_or_default();
    let mut merged = if part("text").is_empty() {
        MergedText {
            text: String::new(),
            conflicts: 0,
        }
    } else {
        merge_text(part("base"), part("text"), preset)
    };
    if merged.text == lf(preset) {
        merged.text.clear();
    }
    merged
}

use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolPageCustomization {
    /// The person's own in the place of the app's (`presets`); empty while
    /// they keep the app's or this device's switch for the site is off.
    pub css: String,
    pub javascript: String,
    /// The switch the site's pages show (`SchoolWebPage::styles`): `None`
    /// when the app has no look for the site.
    #[serde(default)]
    pub styles: Option<bool>,
}
