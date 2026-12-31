use super::*;

/// Only the LMS's exact origin is the LMS: any academic year below it, never
/// a lookalike host, another scheme or port, or an address carrying a user.
#[test]
fn the_lms_origin_is_matched_exactly() {
    assert!(lms_url("https://lms.s.isct.ac.jp/2026/mod/resource/view.php?id=42"));
    assert!(lms_url("https://lms.s.isct.ac.jp/2025/my/"));
    for other in [
        "https://evil.lms.s.isct.ac.jp/2026/mod/resource/view.php?id=42",
        "https://lms.s.isct.ac.jp.evil.example/2026/",
        "http://lms.s.isct.ac.jp/2026/",
        "https://lms.s.isct.ac.jp:8443/2026/",
        "https://user@lms.s.isct.ac.jp/2026/",
    ] {
        assert!(!lms_url(other), "{other}");
    }
}

/// The enrolment list is stored whole or not at all, so a number no year can
/// be must not come through as one.
#[test]
fn a_course_name_gives_a_year_only_when_it_is_one() {
    assert_eq!(year_of("CSC.T243-01[2026]"), Some(2026));
    for name in ["CSC.T243", "Sandbox[A]", "Sandbox[]", "Sandbox[3000000000]"] {
        assert_eq!(year_of(name), None, "{name}");
    }
}

// Course and assignment names reach every shell through this.
#[test]
fn school_text_loses_one_level_of_escaping_and_nothing_else() {
    for (school, shown) in [
        ("Archaeology &amp; Anthropology C", "Archaeology & Anthropology C"),
        ("&lt;b&gt; &quot;x&quot; &apos;y&apos;&nbsp;z", "<b> \"x\" 'y' z"),
        ("&#39;x&#39; &#x41; &#12354;&#x3044;", "'x' A あい"),
        (
            "Archaeology &amp; Biological Anthropology C",
            "Archaeology & Biological Anthropology C",
        ),
        ("&lt;b&gt; &#39;x&#39; &#x41;", "<b> 'x' A"),
        // Double escaping is undone only one level.
        ("R&D & more &amp;amp;", "R&D & more &amp;"),
        // Not an entity, or no character: left as the school wrote it.
        ("&unknown; &#; &; &amp", "&unknown; &#; &; &amp"),
        ("&#0; &#x110000;", "&#0; &#x110000;"),
    ] {
        assert_eq!(decode_entities(school), shown);
    }
}
