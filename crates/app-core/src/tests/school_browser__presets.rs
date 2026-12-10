use super::*;

// The app's looks reach the pages they were written for and no other: never
// a sign-in page, where the person types a password, and never another
// application on the same host.
#[test]
fn a_built_in_look_reaches_only_the_pages_it_was_written_for() {
    for (raw, site) in [
        (
            "https://lms.s.isct.ac.jp/2025/course/view.php?id=1",
            "science-lms",
        ),
        (
            "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/",
            "kyomu",
        ),
        ("https://portal.t4.gsic.titech.ac.jp/ptl/top", "tsubame"),
        ("https://isct.ex-tic.com/idm/user/portal/", "science-portal"),
        (
            "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja",
            "tokyo-portal",
        ),
        (
            "https://syllabus.s.isct.ac.jp/courses?jwc=202602431",
            "syllabus",
        ),
    ] {
        let url = Url::parse(raw).unwrap();
        let look = of_page(&url).unwrap_or_else(|| panic!("{raw}"));
        // The marker Core writes on the page is the one the CSS asks for.
        let marker = serde_json::to_value(SchoolSite::for_url(raw)).unwrap();
        assert_eq!(marker, site);
        assert!(
            look.css
                .contains(&format!(":root[data-isct-site=\"{site}\"]")),
            "{raw}"
        );
    }
    for raw in [
        "https://isct.ex-tic.com/auth/session",
        "https://portal.nap.gsic.titech.ac.jp/GetAccess/Login?Template=userpass_key",
        "https://portal.nap.gsic.titech.ac.jp/portal.pl",
        "https://portal.t4.gsic.titech.ac.jp/ptl/",
        "https://lms.s.isct.ac.jp/2025/login/index.php",
        "https://t2schola.titech.ac.jp/my/",
        "https://rp.nap.gsic.titech.ac.jp/mailauthid/",
        "https://example.com/",
    ] {
        assert!(of_page(&Url::parse(raw).unwrap()).is_none(), "{raw}");
    }
    assert!(covers(SchoolSite::Tsubame) && covers(SchoolSite::Syllabus));
    assert!(!covers(SchoolSite::Library));
}
