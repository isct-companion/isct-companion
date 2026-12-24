//! The school's websites: which one an address belongs to and where each
//! opens.
use super::addresses::{
    EXTIC_HOST, EXTIC_PORTAL, GETACCESS_HOST, GETACCESS_ROUTER_HOST, GETACCESS_START, GUIDE_HOST,
    GUIDE_START, KYOMU_ENTRY, KYOMU_HOST, LIBRARY_HOST, LIBRARY_START, LMS_HOST, LMS_START,
    MAIL_HOST, MAIL_START, OLD_LMS_HOST, SCIENCE_PORTAL_HOST, SYLLABUS_HOST, SYLLABUS_START,
    TOKYO_PORTAL_HOST, TSUBAME_HOST, TSUBAME_START,
};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
pub enum SchoolSite {
    #[serde(rename = "science-portal")]
    SciencePortal,
    #[serde(rename = "science-lms")]
    ScienceLms,
    #[serde(rename = "tokyo-portal")]
    TokyoPortal,
    #[serde(rename = "tokyo-mail")]
    TokyoMail,
    #[serde(rename = "kyomu")]
    Kyomu,
    #[serde(rename = "library")]
    Library,
    #[serde(rename = "tsubame")]
    Tsubame,
    #[serde(rename = "syllabus")]
    Syllabus,
    #[serde(rename = "study-guide")]
    StudyGuide,
}

/// The catalog key of the name of the school site `url` belongs to, for a
/// title such as the HTTP sign-in sheet's (`schoolWeb.signIn.title`);
/// `None` for a page of no school site, which shows its host.
pub fn school_site_name_key(url: &str) -> Option<&'static str> {
    SchoolSite::for_url(url).map(SchoolSite::name_key)
}

impl SchoolSite {
    pub const ALL: [Self; 9] = [
        Self::SciencePortal,
        Self::ScienceLms,
        Self::TokyoPortal,
        Self::TokyoMail,
        Self::Kyomu,
        Self::Library,
        Self::Tsubame,
        Self::Syllabus,
        Self::StudyGuide,
    ];

    pub fn for_url(raw: &str) -> Option<Self> {
        match Url::parse(raw).ok()?.host_str()? {
            LMS_HOST | OLD_LMS_HOST => Some(Self::ScienceLms),
            SYLLABUS_HOST => Some(Self::Syllabus),
            EXTIC_HOST | SCIENCE_PORTAL_HOST => Some(Self::SciencePortal),
            TOKYO_PORTAL_HOST | GETACCESS_HOST | GETACCESS_ROUTER_HOST => Some(Self::TokyoPortal),
            MAIL_HOST => Some(Self::TokyoMail),
            KYOMU_HOST => Some(Self::Kyomu),
            LIBRARY_HOST => Some(Self::Library),
            TSUBAME_HOST => Some(Self::Tsubame),
            GUIDE_HOST => Some(Self::StudyGuide),
            _ => None,
        }
    }

    pub(crate) const fn name_key(self) -> &'static str {
        match self {
            Self::SciencePortal => "web.site.sciencePortal",
            Self::ScienceLms => "web.site.scienceLms",
            Self::TokyoPortal => "webRouter.tokyoTechPortal",
            Self::TokyoMail => "web.site.tokyoMail",
            Self::Kyomu => "web.site.kyomu",
            Self::Library => "web.site.library",
            Self::Tsubame => "web.site.tsubame",
            Self::Syllabus => "common.syllabus",
            Self::StudyGuide => "web.site.studyGuide",
        }
    }

    pub const fn webview_label(self) -> &'static str {
        match self {
            Self::SciencePortal => "school-web-science-portal",
            Self::ScienceLms => "school-web-science-lms",
            Self::TokyoPortal => "school-web-tokyo-portal",
            Self::TokyoMail => "school-web-tokyo-mail",
            Self::Kyomu => "school-web-kyomu",
            Self::Library => "school-web-library",
            Self::Tsubame => "school-web-tsubame",
            Self::Syllabus => "school-web-syllabus",
            Self::StudyGuide => "school-web-study-guide",
        }
    }

    /// The site's entry page: a GET that sends no form and changes nothing,
    /// so opening it again is always safe. A site opens here when it has no
    /// page to show, and a sign-in recovery opens it when the visit kept no
    /// safe page of its own.
    pub const fn start_url(self) -> &'static str {
        match self {
            Self::SciencePortal => EXTIC_PORTAL,
            Self::ScienceLms => LMS_START,
            Self::TokyoPortal => GETACCESS_START,
            Self::TokyoMail => MAIL_START,
            Self::Kyomu => KYOMU_ENTRY,
            Self::Library => LIBRARY_START,
            Self::Tsubame => TSUBAME_START,
            Self::Syllabus => SYLLABUS_START,
            Self::StudyGuide => GUIDE_START,
        }
    }
}
