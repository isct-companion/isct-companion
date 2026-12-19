use super::*;

#[test]
fn sign_in_pages_are_recognized_for_identity_providers_and_services() {
    for raw in [
        "https://isct.ex-tic.com/auth/session",
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/Login?Template=userpass_key",
        "https://lms.s.isct.ac.jp/2025/login/index.php",
        "https://lms.s.isct.ac.jp/2025/auth/saml2/login.php",
        // TSUBAME's own sign-in page, as its ended session lands on it.
        "https://portal.t4.gsic.titech.ac.jp/ptl/",
        "https://portal.t4.gsic.titech.ac.jp/ptl/;jsessionid=3D4C172B",
        "https://portal.t4.gsic.titech.ac.jp/ptl/requestLogin",
        // 教務Web's, on the portal's menu.
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?ReturnUrl=%2fTitech%2fStudent%2f",
    ] {
        assert!(is_login_url(&Url::parse(raw).unwrap()), "{raw}");
    }
    for raw in [
        "https://isct.ex-tic.com/idm/user/portal/",
        "https://lms.s.isct.ac.jp/2025/my/",
        "https://portal.t4.gsic.titech.ac.jp/ptl/top",
        "https://portal.t4.gsic.titech.ac.jp/ptl/ga/sso/",
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja",
        "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/mod_resource/content/1/a.pdf",
    ] {
        assert!(!is_login_url(&Url::parse(raw).unwrap()), "{raw}");
    }
    assert!(!is_identity_login(
        &Url::parse("https://lms.s.isct.ac.jp/2025/login/index.php").unwrap()
    ));
}

#[test]
fn automation_reaches_adapter_sites_and_identity_providers_only() {
    for raw in [
        // Linked from the portal resource menu, browsed only.
        "https://vlmgr-42.edu2024.gsic.titech.ac.jp/idm/upc/",
        "https://yushima2.tmd.ac.jp/",
        "http://lms.s.isct.ac.jp/2025/my/",
        "https://user:secret@lms.s.isct.ac.jp/2025/",
        "https://example.com/",
    ] {
        assert!(automation_target(raw).is_none(), "{raw}");
    }
    // The adapter sites behind that authority, host by host.
    for (raw, site) in [
        ("https://lms.s.isct.ac.jp/", SchoolSite::ScienceLms),
        ("https://t2schola.titech.ac.jp/", SchoolSite::ScienceLms),
        ("https://syllabus.s.isct.ac.jp/", SchoolSite::Syllabus),
        ("https://isct.ex-tic.com/", SchoolSite::SciencePortal),
        ("https://portal.isct.ac.jp/", SchoolSite::SciencePortal),
        ("https://portal.titech.ac.jp/", SchoolSite::TokyoPortal),
        (
            "https://portal.nap.gsic.titech.ac.jp/",
            SchoolSite::TokyoPortal,
        ),
        ("https://rp.nap.gsic.titech.ac.jp/", SchoolSite::TokyoPortal),
        ("https://mailv4.m.titech.ac.jp/", SchoolSite::TokyoMail),
        ("https://kyomu0.gakumu.titech.ac.jp/", SchoolSite::Kyomu),
        ("https://request.libra.titech.ac.jp/", SchoolSite::Library),
        ("https://portal.t4.gsic.titech.ac.jp/", SchoolSite::Tsubame),
        ("https://www.titech.ac.jp/", SchoolSite::StudyGuide),
    ] {
        assert_eq!(SchoolSite::for_url(raw), Some(site), "{raw}");
        assert!(automation_target(raw).is_some(), "{raw}");
    }
    // Outside the school is any other host a view shows, not a school
    // host without an adapter or a sign-in host.
    for raw in [
        "https://vlmgr-42.edu2024.gsic.titech.ac.jp/idm/upc/",
        "https://isct.ex-tic.com/auth/session",
        "about:blank",
    ] {
        assert!(!outside_school(raw), "{raw}");
    }
    for raw in [
        "https://colab.research.google.com/drive/1AbC",
        "http://www.kurims.kyoto-u.ac.jp/~kyodo/kokyuroku/",
    ] {
        assert!(outside_school(raw), "{raw}");
    }
}
