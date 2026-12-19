use super::*;

#[test]
fn language_filter_keeps_readable_text_and_only_inert_links_in_both_versions() {
    let source = r#"<p lang="en">English <a href="https://example.org/">link</a></p><p lang="ja">日本語</p><form>hidden</form><a href="data:text/plain,hidden" onclick="unused">plain</a><p>before<img src="https://lms.s.isct.ac.jp/2025/pluginfile.php/1/mod_label/intro/a.png">after</p>"#;
    let view = project_html(source, false, Some(ContentLanguage::En));
    let original = view.original.unwrap();
    assert!(original.contains("日本語") && !view.preferred.contains("日本語"));
    for html in [&original, &view.preferred] {
        assert!(html.contains("English") && html.contains(r#"href="https://example.org/""#));
        assert!(html.contains("plain") && !html.contains("hidden") && !html.contains("onclick"));
        assert!(html.contains("<p>beforeafter</p>"), "{html}");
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
        assert!(
            html.contains(&format!(r#"<a href="{file}" class="lmsFile">"#)),
            "{html}"
        );
        for url in outside {
            assert!(html.contains(&format!(r#"<a href="{url}">"#)), "{html}");
        }
    }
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
            assert_eq!(
                marks.replace_all(&mark_schedule(&safe, Some(lesson)), ""),
                safe
            );
        }
    }
}
