//! Read real teacher HTML from the REST capture directory described in
//! `net__moodle__mapping.rs`. Course content stays outside the repository.
use super::*;
use crate::schedule::lms_reader::{LocalizedReaderDoc, ReaderBlock};

/// Every section summary and activity description of a real course keeps
/// all of its visible text, in order, links only over https, and a lesson
/// table marks at most one row as the current lesson, whichever it is.
#[test]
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
    let hidden = Selector::parse(&format!("{DROPPED}, {ACTIVITY_DATES}")).unwrap();
    let row_spans = Selector::parse("td[rowspan], th[rowspan]").unwrap();
    let linked_images = Selector::parse("a[href] img[src]").unwrap();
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
        let parsed = project(body, true, None);
        let doc = &parsed.preferred;
        // A new real course can invalidate these reader assumptions (slotledger 2dj00k).
        // Fail the capture check so the affected shell can be revisited.
        assert!(
            page.select(&row_spans)
                .filter(|cell| !skipped.contains(&cell.id()))
                .all(|cell| cell.attr("rowspan").unwrap().trim() == "1"),
            "a real course uses row spans"
        );
        assert!(
            page.select(&linked_images)
                .all(|image| skipped.contains(&image.id())),
            "a real course uses a linked image; check its click target"
        );
        let mut shown = String::new();
        for block in &doc.blocks {
            if let RichBlock::Files { files } = block {
                assert!(
                    files.iter().all(|file| file.note.is_none()),
                    "real course has attachment notes the native reader must show"
                );
                for file in files {
                    shown.push_str(&file.name);
                    shown.push_str(file.note.as_deref().unwrap_or_default());
                }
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
        for link in doc.spans().filter_map(|span| span.link.as_ref()) {
            assert!(link.url.starts_with("https://"), "{} in {body}", link.url);
        }
        for language in [ContentLanguage::Ja, ContentLanguage::En] {
            assert_eq!(project(body, true, Some(language)).source(), doc);
        }
        let reader = LocalizedReaderDoc::from(parsed);
        for lesson in 1..=16 {
            let mut marked = reader.clone();
            marked.mark_schedule(Some(lesson));
            for block in &marked.preferred.blocks {
                if let ReaderBlock::Table { rows } = block {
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
