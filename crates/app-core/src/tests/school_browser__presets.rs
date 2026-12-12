use super::*;
use std::collections::HashMap;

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
        let styled = site_of_page(&url).unwrap_or_else(|| panic!("{raw}"));
        // The marker Core writes on the page is the one the CSS asks for.
        assert_eq!(serde_json::to_value(styled).unwrap(), site);
        assert!(SITES.contains(&styled) && settings_key(styled).is_some());
        assert!(
            of_site(styled)
                .unwrap()
                .css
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
        assert!(site_of_page(&Url::parse(raw).unwrap()).is_none(), "{raw}");
    }
}

// The looks reach a page from the start of its document. Only the sites
// switched on are in them; a person's broken script is a script of its own,
// so the sheets still apply; and the same switches give the same scripts, so
// Core sends again (and reloads) only on a change.
#[test]
fn the_document_scripts_carry_only_the_sites_switched_on() {
    let mut own = HashMap::new();
    assert!(document_scripts(&own).is_empty());
    own.insert(
        SchoolSite::Syllabus,
        SchoolPageCustomization {
            styles: Some(false),
            ..Default::default()
        },
    );
    own.insert(
        SchoolSite::Kyomu,
        SchoolPageCustomization {
            styles: Some(true),
            css: "body{color:red}".into(),
            javascript: "if (".into(),
        },
    );
    own.insert(
        SchoolSite::ScienceLms,
        SchoolPageCustomization {
            styles: Some(true),
            ..Default::default()
        },
    );
    let scripts = document_scripts(&own);
    let [sheets, lms, kyomu] = scripts.as_slice() else {
        panic!("one script of sheets and one per site switched on");
    };
    assert!(sheets.contains(r#""kyomu":["#) && sheets.contains(r#""science-lms":["#));
    assert!(!sheets.contains(r#""syllabus":["#));
    // The person's sheet stands in the place of the app's.
    assert!(sheets.contains("body{color:red}") && !sheets.contains(&json(KYOMU.css)));
    assert!(sheets.contains(&json(LMS.css)) && !sheets.contains("if ("));
    assert!(lms.contains(r#"!=="science-lms")return"#) && lms.contains(LMS.js));
    assert!(kyomu.contains(r#"!=="kyomu")return"#) && kyomu.contains("if ("));
    assert_eq!(document_scripts(&own), scripts);
}
