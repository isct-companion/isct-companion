//! Every address of the school's own services that the app names: hosts,
//! origins, entry pages and the domains their data is kept under. The one
//! file of Core and the desktop app that spells a school domain
//! (`yarn core:layers` checks); the privileged VPN helper, which carries no
//! app crate, keeps its own copy of the VPN's. What the page at an address
//! means is its reader's.

macro_rules! host {
    (extic) => {
        "isct.ex-tic.com"
    };
    (lms) => {
        "lms.s.isct.ac.jp"
    };
    (syllabus) => {
        "syllabus.s.isct.ac.jp"
    };
    (getaccess) => {
        "portal.nap.gsic.titech.ac.jp"
    };
    (getaccess_router) => {
        "rp.nap.gsic.titech.ac.jp"
    };
    (kyomu) => {
        "kyomu0.gakumu.titech.ac.jp"
    };
    (guide) => {
        "www.titech.ac.jp"
    };
    (apm) => {
        "apm.nap.gsic.titech.ac.jp"
    };
}

/// The academic-year path the school serves Moodle under. It has been this
/// one since the merger; if the school moves the LMS to another, this is
/// the one place that names it.
macro_rules! lms_year {
    () => {
        "2025"
    };
}

macro_rules! https {
    ($host:ident, $path:expr) => {
        concat!("https://", host!($host), $path)
    };
}

// The Science Tokyo account's services.

/// The school's own registrable domain.
pub const SCHOOL_DOMAIN: &str = "isct.ac.jp";
/// The registrable domains the Science Tokyo account's websites keep their
/// data under (cookies, storage, caches), by the cookie domains measured on
/// Extic, the LMS and the portal.
pub const SCIENCE_DOMAINS: &[&str] = &[SCHOOL_DOMAIN, "ex-tic.com"];
/// The Google Workspace domain of the school's student accounts.
pub const GOOGLE_HOSTED_DOMAIN: &str = "m.isct.ac.jp";

/// Extic, the Science Tokyo account's identity provider and portal.
pub const EXTIC_HOST: &str = host!(extic);
pub const EXTIC_ORIGIN: &str = https!(extic, "");
pub const EXTIC_PORTAL: &str = https!(extic, "/idm/user/portal/");
/// The page whose cookies are the Science Tokyo identity.
pub const EXTIC_SESSION: &str = https!(extic, "/auth/session");
/// Where the portal lists the account's second factors.
pub const EXTIC_OTP_SETTINGS: &str = https!(extic, "/idm/user/mfa_setting/");
/// Where the portal registers an App OTP.
pub const EXTIC_OTP_ADD: &str = https!(extic, "/idm/user/totp_setting/add");
/// The Science Tokyo portal's own host, which sends people on to Extic.
pub const SCIENCE_PORTAL_HOST: &str = "portal.isct.ac.jp";

pub const LMS_HOST: &str = host!(lms);
/// T2SCHOLA, the LMS before the merger, which still serves old courses.
pub const OLD_LMS_HOST: &str = "t2schola.titech.ac.jp";
/// The LMS site root.
pub const LMS_WWWROOT: &str = https!(lms, concat!("/", lms_year!()));
/// The path every LMS page lives under.
pub const LMS_PATH: &str = concat!("/", lms_year!(), "/");
pub const LMS_START: &str = https!(lms, concat!("/", lms_year!(), "/"));
/// The LMS dashboard: opening it starts the SAML hand-off that ends in a
/// Moodle session, and it is the page that proves an LMS session.
pub const LMS_HOME: &str = https!(lms, concat!("/", lms_year!(), "/my/"));

pub const SYLLABUS_HOST: &str = host!(syllabus);
pub const SYLLABUS_ORIGIN: &str = https!(syllabus, "");
pub const SYLLABUS_START: &str = https!(syllabus, "/");

// The Tokyo Tech account's services.

/// The registrable domain of the Tokyo Tech account's websites (GetAccess,
/// 教務Web, the portal, mail, the library, TSUBAME).
pub const TOKYO_TECH_DOMAINS: &[&str] = &["titech.ac.jp"];

/// The Tokyo Tech portal's top page: where its sign-in starts in a browser
/// and where GetAccess sends a rejected one.
pub const TOKYO_PORTAL_HOST: &str = "portal.titech.ac.jp";
/// GetAccess, the Tokyo Tech account's identity provider.
pub const GETACCESS_HOST: &str = host!(getaccess);
/// GetAccess's resource list: where a sign-in starts (the agreement page
/// follows) and the page whose portal menu proves a Tokyo Tech identity
/// (`approach/getaccess-cert-page-redirect`).
pub const GETACCESS_START: &str = https!(getaccess, "/GetAccess/ResourceList?lang=ja");
pub const GETACCESS_LOGIN: &str = https!(getaccess, "/GetAccess/Login");
/// The resource proxy GetAccess hands the account and password to before
/// it asks for the second factor.
pub const GETACCESS_ROUTER_HOST: &str = host!(getaccess_router);
pub const GETACCESS_ROUTER: &str = https!(getaccess_router, "/");

pub const KYOMU_HOST: &str = host!(kyomu);
pub const KYOMU_ORIGIN: &str = https!(kyomu, "");
/// 教務Web's sign-in entry: the page that starts the GetAccess ticket round
/// trip, and the menu every student page is opened from in a browser. A
/// deep page opened without it only lands on the portal menu.
pub const KYOMU_ENTRY: &str = https!(kyomu, "/Titech/Default.aspx");
/// The student top, whose side menu links the pages this account has.
pub const KYOMU_STUDENT_TOP: &str = https!(kyomu, "/Titech/Student/");

pub const MAIL_HOST: &str = "mailv4.m.titech.ac.jp";
pub const MAIL_START: &str = "https://mailv4.m.titech.ac.jp/cgi-bin/loginweb";
pub const LIBRARY_HOST: &str = "request.libra.titech.ac.jp";
pub const LIBRARY_START: &str = "https://request.libra.titech.ac.jp/portal/user.php?plang=jpn";
pub const TSUBAME_HOST: &str = "portal.t4.gsic.titech.ac.jp";
/// The Tokyo Tech portal SSO entry; it signs in with the same GetAccess
/// login as 教務Web instead of a mailed one-time code.
pub const TSUBAME_START: &str = "https://portal.t4.gsic.titech.ac.jp/ptl/ga/sso/";

/// The public site the study guides are published on.
pub const GUIDE_HOST: &str = host!(guide);
/// 学修案内等一覧, where the student site's 学修案内 (理工学系) links; the
/// guide PDFs live under `/guide/`.
pub const GUIDE_START: &str = https!(guide, "/student/students/life/resources");
pub const UNDERGRADUATE_GUIDE: &str = https!(guide, "/guide/guide_2026/gakubu1/pdf/01.pdf");
pub const GRADUATE_HUMANITIES_GUIDE: &str =
    https!(guide, "/guide/guide_2026/graduate/pdf/03-01.pdf");
pub const GRADUATE_ENTREPRENEURSHIP_GUIDE: &str =
    https!(guide, "/guide/guide_2026/graduate/pdf/03-06.pdf");
pub const GRADUATE_GENERAL_GUIDE: &str = https!(guide, "/guide/guide_2026/graduate/pdf/01-01.pdf");

/// The F5 APM in front of the campus VPN, and the SSL-VPN entry the
/// portal's resource menu links to.
pub const CAMPUS_APM_HOST: &str = host!(apm);
pub const CAMPUS_APM_ENTRY: &str = https!(apm, "/");
