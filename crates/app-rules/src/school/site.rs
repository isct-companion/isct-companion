//! The school's websites: which one an address belongs to, where each opens
//! and the domains they keep their data under.
use serde::{Deserialize, Serialize};
use url::Url;

/// The registrable domains the Science Tokyo account's websites keep their
/// data under (cookies, storage, caches), by the cookie domains measured on
/// Extic, the LMS and the portal.
pub const SCIENCE_DOMAINS: &[&str] = &["isct.ac.jp", "ex-tic.com"];

/// The registrable domain of the Tokyo Tech account's websites (GetAccess,
/// 教務Web, the portal, mail, the library, TSUBAME).
pub const TOKYO_TECH_DOMAINS: &[&str] = &["titech.ac.jp"];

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
            "lms.s.isct.ac.jp" | "t2schola.titech.ac.jp" => Some(Self::ScienceLms),
            "syllabus.s.isct.ac.jp" => Some(Self::Syllabus),
            "isct.ex-tic.com" | "portal.isct.ac.jp" => Some(Self::SciencePortal),
            "portal.titech.ac.jp" | "portal.nap.gsic.titech.ac.jp" | "rp.nap.gsic.titech.ac.jp" => {
                Some(Self::TokyoPortal)
            }
            "mailv4.m.titech.ac.jp" => Some(Self::TokyoMail),
            "kyomu0.gakumu.titech.ac.jp" => Some(Self::Kyomu),
            "request.libra.titech.ac.jp" => Some(Self::Library),
            "portal.t4.gsic.titech.ac.jp" => Some(Self::Tsubame),
            "www.titech.ac.jp" => Some(Self::StudyGuide),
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
            Self::SciencePortal => "https://isct.ex-tic.com/idm/user/portal/",
            Self::ScienceLms => "https://lms.s.isct.ac.jp/2025/",
            Self::TokyoPortal => {
                "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja"
            }
            Self::TokyoMail => "https://mailv4.m.titech.ac.jp/cgi-bin/loginweb",
            Self::Kyomu => "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx",
            Self::Library => "https://request.libra.titech.ac.jp/portal/user.php?plang=jpn",
            // The Tokyo Tech portal SSO entry; it signs in with the same
            // GetAccess login as 教務Web instead of a mailed one-time code.
            Self::Tsubame => "https://portal.t4.gsic.titech.ac.jp/ptl/ga/sso/",
            Self::Syllabus => "https://syllabus.s.isct.ac.jp/",
            // 学修案内等一覧, where the student site's 学修案内 (理工学系) links;
            // the guide PDFs live under www.titech.ac.jp/guide/.
            Self::StudyGuide => "https://www.titech.ac.jp/student/students/life/resources",
        }
    }
}
