//! Real teacher HTML is a course's own, so none is committed. The
//! `moodle_ws_captures` test reads the `core_course_get_contents.json`
//! saved as described in `net__moodle__mapping.rs`, from the directory in
//! `MOODLE_WS_CAPTURES`, and is compiled only when that variable names a
//! directory (`build.rs`); a missing file fails the test. The other tests feed
//! the parser generic markup: script, event handlers and `javascript:` links
//! never appear in a capture, so a capture cannot show they are dropped.
//!
//! `MOODLE_WS_CAPTURES=/path/to/dir cargo test -p app-core --lib schedule::lms_html`
use super::*;

/// Every link of a document with the text it carries.
fn links(doc: &RichDoc) -> Vec<(String, RichLinkKind, String)> {
    doc.spans()
        .filter_map(|span| {
            let link = span.link.as_ref()?;
            Some((span.text.clone(), link.kind, link.url.clone()))
        })
        .collect()
}

#[test]
fn teacher_html_becomes_an_inert_document_with_its_text_and_safe_links() {
    let html = concat!(
        r#"<div class="summarytext" onclick="steal()"><h1>Week 1</h1>"#,
        r#"<p style="color:red">Read <b>this</b> &amp; <a href="https://lms.s.isct.ac.jp/x.pdf" target="_blank">that</a>.</p>"#,
        r#"<a href="javascript:alert(1)">bad</a> <a href="http://plain.example/">plain</a>"#,
        r#"<a href="https://lms.s.isct.ac.jp/2026/course/view.php?id=8#coursecontentcollapse3">fold</a>"#,
        r#"<img src="https://lms.s.isct.ac.jp/pluginfile.php/1/diagram.png" alt="Diagram">"#,
        r#"<img src="https://lms.s.isct.ac.jp/theme/image.php/icon">"#,
        r#"<table><tr><td colspan="2" width="9">cell</td></tr></table>"#,
        r#"<script>steal()</script><form><input value="x"></form><iframe src="https://evil"></iframe>"#,
        r#"<div data-region="activity-dates">Opened: today</div></div>"#,
    );
    let doc = project(html, true, None).preferred;
    assert_eq!(
        doc.plain_text(),
        "Week 1\n\nRead this & that.\n\nbad plainDiagram\n\ncell"
    );
    assert_eq!(
        links(&doc),
        [
            (
                "that".into(),
                RichLinkKind::Page,
                "https://lms.s.isct.ac.jp/x.pdf".into()
            ),
            (
                "Diagram".into(),
                RichLinkKind::Image,
                "https://lms.s.isct.ac.jp/pluginfile.php/1/diagram.png".into()
            ),
        ]
    );
    let RichBlock::Table { rows } = &doc.blocks[3] else {
        panic!("{:?}", doc.blocks[3]);
    };
    assert_eq!(rows[0].cells[0].colspan, 2);
    // Activity dates stay where they are not asked to go.
    assert_eq!(
        document(r#"<div data-region="activity-dates">Due</div>"#).plain_text(),
        "Due"
    );
    // Instructions keep their paragraphs, breaks and list items as lines for
    // the agent; markup and runs of spaces do not reach it.
    assert_eq!(
        plain_text(
            r#"<p>Submit <b>one</b>   PDF.</p>
            <p>Name it<br>ID_name.pdf</p>
            <ol><li>Part A</li><li>Part <i>B</i><ul><li>B.1</li></ul></li></ol>
            <div>Due &amp; late rules</div>"#
        ),
        "Submit one PDF.\n\nName it\nID_name.pdf\n\n1. Part A\n2. Part B\n  - B.1\n\nDue & late rules"
    );
}

/// Moodle's attachment lists and a folder's files read as files, and a
/// forum post as an announcement with its date and the start of its text.
#[test]
fn file_lists_and_forum_posts_become_their_own_blocks() {
    let file = "https://lms.s.isct.ac.jp/2026/pluginfile.php/9/mod_forum/attachment/3/%E8%B3%87%E6%96%99.pdf";
    let html = format!(
        concat!(
            r#"<article id="announcement-p3" data-source-url="https://lms.s.isct.ac.jp/2026/mod/forum/discuss.php?d=7">"#,
            "<h5>休講のお知らせ</h5><time>2026年 4月 13日 10:05</time>",
            r#"<div id="post-content-3"><p>Today's class is cancelled.</p>"#,
            r#"<ul><li><a href="{file}">資料.pdf</a> 4月13日</li></ul></div></article>"#,
            r#"<article id="announcement-p4"><h5>Next</h5><p>See you.</p></article>"#,
        ),
        file = file
    );
    let doc = document(&html);
    assert_eq!(
        doc.blocks[0],
        RichBlock::Announcement {
            id: "announcement-p3".into(),
            source_url: Some("https://lms.s.isct.ac.jp/2026/mod/forum/discuss.php?d=7".into()),
            title: "休講のお知らせ".into(),
            posted_at: Some("2026-04-13T10:05:00+09:00".into()),
            excerpt: "Today's class is cancelled. - 資料.pdf (4月13日)".into(),
        }
    );
    assert_eq!(
        doc.blocks[2],
        RichBlock::Files {
            files: vec![RichFile {
                name: "資料.pdf".into(),
                url: file.into(),
                note: Some("4月13日".into()),
            }]
        }
    );
    assert!(matches!(&doc.blocks[3], RichBlock::Announcement { excerpt, .. } if excerpt == "See you."));
    assert_eq!(doc.attachments(), [("資料.pdf".into(), file.into())]);
}

/// Rows of a lesson schedule table are marked against the lesson the course
/// is at; a table without numbered lessons is left as it is.
#[test]
fn schedule_rows_are_marked_against_the_current_lesson() {
    let mut doc = document(concat!(
        "<table><tr><th>回</th><th>内容</th></tr>",
        "<tr><td>第1回</td><td>Intro</td></tr>",
        "<tr><td>第２回</td><td>休講</td></tr>",
        "<tr><td>3回目</td><td>Parsing</td></tr>",
        "<tr><td>4</td><td>Types</td></tr></table>",
        "<table><tr><td>a</td></tr><tr><td>b</td></tr></table>",
    ));
    doc.mark_schedule(Some(3));
    let marks = |block: &RichBlock| match block {
        RichBlock::Table { rows } => rows.iter().map(|row| row.mark).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        marks(&doc.blocks[0]),
        [
            None,
            Some(RichRowMark::Past),
            Some(RichRowMark::Off),
            Some(RichRowMark::Now),
            None
        ]
    );
    assert_eq!(marks(&doc.blocks[1]), [None, None]);
}

#[test]
fn language_projection_uses_explicit_markers_and_preserves_the_original() {
    let source = concat!(
        r#"<p>Unmarked announcement</p><p lang="ja">日本語</p>"#,
        r#"<p lang="en-GB"><a href="https://lms.s.isct.ac.jp/2026/pluginfile.php/1/sheet.pdf">English file</a></p>"#,
        r#"<div lang="ja">別の文 <span lang="en">Nested English</span></div>"#,
        r#"<p>連絡先：A<br>Contact: B</p><script>unsafe()</script>"#,
    );
    let view = project(source, false, Some(ContentLanguage::En));
    let preferred = view.preferred.plain_text();
    assert_eq!(
        preferred,
        "Unmarked announcement\n\nEnglish file\n\nNested English\n\n連絡先：A\nContact: B"
    );
    assert_eq!(links(&view.preferred)[0].1, RichLinkKind::File);
    let original = view.original.unwrap().plain_text();
    assert!(original.contains("別の文") && original.contains("English file"));
    assert!(!original.contains("unsafe()"));
    let only = r#"<p lang="ja">日本語</p><script lang="en">unsafe()</script>"#;
    let view = project(only, false, Some(ContentLanguage::En));
    assert_eq!(view.preferred.plain_text(), "日本語");
    assert!(view.original.is_none());
    assert!(project(source, false, None)
        .preferred
        .plain_text()
        .contains("日本語"));
}

/// Every section summary and activity description of a real course keeps
/// all of its visible text, in order, links only over https, and a lesson
/// table marks at most one row as the current lesson, whichever it is.
#[test]
#[cfg(moodle_ws_captures)]
fn captured_teacher_html_keeps_its_text() {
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
    let hidden = Selector::parse(&format!("{DROPPED}, {ACTIVITY_DATES}, article time")).unwrap();
    for body in bodies {
        let page = Html::parse_fragment(head(body, MAX_SOURCE));
        let skipped: HashSet<NodeId> = page
            .select(&hidden)
            .flat_map(|element| element.descendants().map(|node| node.id()))
            .collect();
        let source: String = page
            .root_element()
            .descendants()
            .filter(|node| !skipped.contains(&node.id()))
            .filter(|node| {
                !node.ancestors().any(|parent| {
                    matches!(parent.value(), Node::Element(a) if a.name() == "a"
                        && safe_url(a.attr("href")).is_some_and(|url| collapse_control(&url, a.attr("href").unwrap_or_default())))
                })
            })
            .filter_map(|node| node.value().as_text().map(|text| text.to_string()))
            .collect::<String>()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let doc = project(body, true, None).preferred;
        let mut shown = String::new();
        for block in &doc.blocks {
            match block {
                RichBlock::Code { text } => shown.push_str(text),
                RichBlock::Files { files } => {
                    for file in files {
                        shown.push_str(&file.name);
                        shown.push_str(file.note.as_deref().unwrap_or_default());
                    }
                }
                RichBlock::Announcement { title, .. } => shown.push_str(title),
                _ => {}
            }
            let one = RichDoc {
                blocks: vec![block.clone()],
            };
            for span in one.spans().filter(|span| {
                span.link
                    .as_ref()
                    .is_none_or(|link| link.kind != RichLinkKind::Image)
            }) {
                shown.push_str(&span.text);
            }
        }
        let mut shown = shown.chars().filter(|c| !c.is_whitespace());
        assert!(
            source.chars().all(|c| shown.any(|s| s == c)),
            "text lost from {body}"
        );
        for (_, _, url) in links(&doc) {
            assert!(url.starts_with("https://"), "{url} in {body}");
        }
        for lesson in 1..=16 {
            let mut marked = doc.clone();
            marked.mark_schedule(Some(lesson));
            for block in &marked.blocks {
                if let RichBlock::Table { rows } = block {
                    let now = rows
                        .iter()
                        .filter(|row| row.mark == Some(RichRowMark::Now))
                        .count();
                    assert!(now <= 1, "{now} current rows in {body}");
                }
            }
        }
    }
}
