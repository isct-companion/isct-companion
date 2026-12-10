//! The looks built into the app for the school sites
//! (`resources/site-styles`): a stylesheet written against each site's own
//! layers, and the small DOM additions it needs. They apply while the
//! device's styles switch for the site's kind of page is on
//! (`SchoolPageCustomization::styles`), before the person's own CSS and
//! script for that kind, which can change them.

use super::policy::is_login_url;
use crate::lifecycle::SchoolSite;
use url::Url;

pub(super) struct Preset {
    /// Form controls for every site (`controls.css`), then the site's own
    /// sheet. Scoped by the site's marker, `:root[data-isct-site="…"]`.
    pub(super) css: &'static str,
    /// The site's script after the helpers the sites share, in one scope.
    pub(super) script: &'static str,
}

macro_rules! preset {
    ($site:literal) => {
        Preset {
            css: concat!(
                include_str!("../../../../resources/site-styles/controls.css"),
                include_str!(concat!("../../../../resources/site-styles/", $site, ".css"))
            ),
            script: concat!(
                "(()=>{",
                include_str!("../../../../resources/site-styles/controls.js"),
                include_str!(concat!("../../../../resources/site-styles/", $site, ".js")),
                "})()"
            ),
        }
    };
}

static LMS: Preset = preset!("lms");
static KYOMU: Preset = preset!("kyomu");
static TSUBAME: Preset = preset!("tsubame");
static SCIENCE_PORTAL: Preset = preset!("science-portal");
static TOKYO_PORTAL: Preset = preset!("tokyo-portal");
static SYLLABUS: Preset = preset!("syllabus");

/// Whether the app has a look for `site`'s pages.
pub(crate) fn covers(site: SchoolSite) -> bool {
    Url::parse(site.start_url()).is_ok_and(|start| of_page(&start).is_some())
}

/// The look for the page at `url`: only the pages it was written for. The
/// sign-in pages stay as the school made them, and so do a site's other
/// hosts (the old T2SCHOLA beside the LMS) and the other pages of the Tokyo
/// Tech portal's host, which are other applications.
pub(super) fn of_page(url: &Url) -> Option<&'static Preset> {
    if is_login_url(url) {
        return None;
    }
    match url.host_str()? {
        "lms.s.isct.ac.jp" => Some(&LMS),
        "kyomu0.gakumu.titech.ac.jp" => Some(&KYOMU),
        "portal.t4.gsic.titech.ac.jp" => Some(&TSUBAME),
        "isct.ex-tic.com" => Some(&SCIENCE_PORTAL),
        "syllabus.s.isct.ac.jp" => Some(&SYLLABUS),
        "portal.nap.gsic.titech.ac.jp" if url.path() == "/GetAccess/ResourceList" => {
            Some(&TOKYO_PORTAL)
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/school_browser__presets.rs"]
mod tests;
