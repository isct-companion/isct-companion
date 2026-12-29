use super::*;

#[test]
fn language_filter_keeps_readable_text_and_only_inert_links_in_both_versions() {
    let source = r#"<p lang="en">English <a href="https://example.org/">link</a></p><p lang="ja">日本語</p><form>hidden</form><a href="data:text/plain,hidden" onclick="unused">plain</a>"#;
    let view = project_html(source, false, Some(ContentLanguage::En));
    let original = view.original.unwrap();
    assert!(original.contains("日本語") && !view.preferred.contains("日本語"));
    for html in [&original, &view.preferred] {
        assert!(html.contains("English") && html.contains(r#"href="https://example.org/""#));
        assert!(html.contains("plain") && !html.contains("hidden") && !html.contains("onclick"));
    }
}

/// The school's lesson template, which many teachers leave as it came.
#[test]
fn only_a_template_with_nothing_filled_in_counts_as_empty() {
    let template = "<p>授業計画： -</p><p>課題：-</p><p>Course schedule: -<br>Objectives: -</p>";
    assert!(unfilled_template(template));
    for filled in [
        template.replace("課題：-", "課題：レポート"),
        template.replace("課題：-", r#"課題：<img src="plan.png">"#),
        "<p>授業計画：</p><p>構文解析</p>".into(),
    ] {
        assert!(!unfilled_template(&filled), "{filled}");
    }
}

/// The shells draw a marked link as that file and any other as a link.
#[test]
fn only_files_lms_serves_are_marked_and_marking_a_schedule_keeps_them() {
    let file = "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/a.zip";
    let outside = [
        "https://example.org/a.zip",
        "https://example.org/pluginfile.php/1/a.zip",
        "https://lms.s.isct.ac.jp/2025/mod/resource/view.php?id=1",
    ];
    let source = format!(
        r#"<table><tr><td>1</td><td><a href="{file}" class="own">a</a></td></tr><tr><td>2</td><td>{}</td></tr></table>"#,
        outside
            .map(|url| format!(r#"<a href="{url}">c</a>"#))
            .concat()
    );
    let safe = project_html(&source, false, None).preferred;
    for html in [&safe, &mark_schedule(&safe, Some(2))] {
        assert!(html.contains(&format!(r#"<a href="{file}" class="lmsFile">"#)), "{html}");
        for url in outside {
            assert!(html.contains(&format!(r#"<a href="{url}">"#)), "{html}");
        }
    }
}

const PICTURE: &str =
    "https://lms.s.isct.ac.jp/2025/pluginfile.php/1/mod_label/intro/%E6%9D%BF%E6%9B%B8.png";

/// Opening a course sends no request to another site, and no shell decides
/// which picture to load.
#[test]
fn only_lms_attachments_stay_as_pictures_and_each_is_in_the_link_it_opens() {
    let elsewhere = "https://example.org/full";
    let source = format!(
        r#"<p>a<img src="https://lms.s.isct.ac.jp/2025/theme/image.php/boost/core/1/f/pdf"><img src="https://example.org/pluginfile.php/1/a.png"><img src="/2025/pluginfile.php/1/a.png"><img src="data:image/png;base64,AA">b</p><p><img src="{PICTURE}" alt=" " width="300px" height="20%" style="width:9px" onerror="x()"></p><a href="{elsewhere}"><img src="{PICTURE}" alt="A &quot;board&quot;"></a>"#
    );
    let safe = project_html(&source, false, None).preferred;
    assert_eq!(
        safe,
        format!(
            r#"<p>ab</p><p><a href="{PICTURE}" class="lmsFile"><img src="{PICTURE}" alt="板書.png" width="300"></a></p><a href="{elsewhere}"><img src="{PICTURE}" alt="A &quot;board&quot;"></a>"#
        )
    );
    assert!(!pictures_only(&safe));
    assert!(pictures_only(
        &project_html(&format!(r#"<p> <img src="{PICTURE}"></p>"#), true, None).preferred
    ));
    // A picture is something to read: its language's version is not empty.
    let only = format!(r#"<p lang="ja"><img src="{PICTURE}"></p><p lang="en">words</p>"#);
    let view = project_html(&only, false, Some(ContentLanguage::Ja));
    assert!(view.preferred.contains(PICTURE) && !view.preferred.contains("words"));
}

#[test]
fn text_is_cut_at_its_pictures_but_never_inside_a_list_or_a_table() {
    let picture = |opens: &str| LmsBlock::Picture {
        source: PICTURE.into(),
        opens: opens.into(),
        name: "板書.png".into(),
        width: None,
        height: None,
    };
    let text = |html: &str| LmsBlock::Text { html: html.into() };
    let safe = |html: &str| project_html(html, false, None).preferred;
    let image = format!(r#"<img src="{PICTURE}">"#);
    let cut = |html: &str| lms_blocks(&safe(html));
    assert_eq!(
        cut(&format!("<div><b>a{image}b</b></div><p>{image}</p>{image}<p>c</p>")),
        [
            text("<div><b>a</b></div>"),
            picture(PICTURE),
            text("<div><b>b</b></div>"),
            picture(PICTURE),
            picture(PICTURE),
            text("<p>c</p>"),
        ]
    );
    let page = "https://example.org/";
    for whole in [
        format!(r#"<ol><li>a<a href="{page}">{image}</a></li><li>b</li></ol>"#),
        format!(
            r#"<table><tbody><tr><td>1<a href="{page}">{image}</a></td><td>b</td></tr></tbody></table>"#
        ),
    ] {
        let found = cut(&whole);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(matches!(&found[0], LmsBlock::Text { html } if html.contains(">b</")));
        assert_eq!(found[1], picture(page));
    }
    let marked = mark_schedule(
        &safe(&format!("<table><tr><td>1</td></tr><tr><td>2{image}</td></tr></table>")),
        Some(2),
    );
    assert!(marked.contains("lmsRowNow") && marked.matches("<img").count() == 1);
    assert!(
        matches!(&lms_blocks(&marked)[0], LmsBlock::Text { html } if html.contains("lmsRowNow"))
    );
}

#[cfg(moodle_ws_captures)]
#[test]
fn captured_teacher_html_stays_inert_and_schedule_marks_only_add_classes() {
    let path =
        std::path::Path::new(env!("MOODLE_WS_CAPTURES")).join("core_course_get_contents.json");
    let raw = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let contents: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let mut bodies = Vec::new();
    for section in contents.as_array().unwrap() {
        bodies.extend(section["summary"].as_str());
        for module in section["modules"].as_array().into_iter().flatten() {
            bodies.extend(module["description"].as_str());
        }
    }
    assert!(
        bodies.iter().any(|body| !body.trim().is_empty()),
        "the captured course has teacher text"
    );
    let marks = Regex::new(r#" class="lmsRow[A-Za-z ]*""#).unwrap();
    for body in bodies {
        let safe = project_html(body, true, None).preferred;
        let lower = safe.to_lowercase();
        for inert in [
            "<script",
            "<iframe",
            "<form",
            "<style",
            "javascript:",
            " style=",
            " onclick=",
        ] {
            assert!(!lower.contains(inert), "{inert} in {safe}");
        }
        for lesson in 1..=16 {
            assert_eq!(marks.replace_all(&mark_schedule(&safe, Some(lesson)), ""), safe);
        }
    }
}
