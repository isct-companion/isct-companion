//! Teacher HTML read from the REST capture directory described in
//! `net__moodle__mapping.rs` (course content stays outside the repository),
//! and the parser's stack bound.
use super::*;
#[cfg(moodle_ws_captures)]
use crate::schedule::lms_reader::{LocalizedReaderDoc, ReaderBlock};

/// Every section summary and activity description of a real course keeps
/// all of its visible text, in order, links and pictures only over https;
/// table cells take disjoint grid slots, and a lesson table marks at most
/// one row as the current lesson, whichever it is.
#[cfg(moodle_ws_captures)]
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
        // A new real course can invalidate this reader assumption (slotledger 2dj00k).
        // Fail the capture check so the affected shell can be revisited.
        for block in &doc.blocks {
            match block {
                RichBlock::Table { rows } => {
                    let mut slots = HashSet::new();
                    for (index, row) in rows.iter().enumerate() {
                        for cell in &row.cells {
                            for r in index..index + cell.rowspan as usize {
                                assert!(r < rows.len(), "row span past the table in {body}");
                                for c in cell.column..cell.column + cell.colspan {
                                    assert!(slots.insert((r, c)), "cells overlap in {body}");
                                }
                            }
                        }
                    }
                }
                RichBlock::Files { files } => assert!(
                    files.iter().all(|f| f.note.is_none()),
                    "real course has attachment notes the native reader must show"
                ),
                _ => {}
            }
        }
        let mut shown = String::new();
        for block in &doc.blocks {
            if let RichBlock::Files { files } = block {
                for file in files {
                    shown.push_str(&file.name);
                    shown.push_str(file.note.as_deref().unwrap_or_default());
                }
            }
            let one = RichDoc {
                blocks: vec![block.clone()],
            };
            for span in one.spans().filter(|span| span.image.is_none()) {
                shown.push_str(&span.text);
            }
        }
        let mut shown = shown.chars().filter(|c| !c.is_whitespace());
        assert!(
            source.chars().all(|c| shown.any(|s| s == c)),
            "text lost from {body}"
        );
        for url in doc.spans().flat_map(|span| {
            span.link
                .as_ref()
                .map(|link| &link.url)
                .into_iter()
                .chain(&span.image)
        }) {
            assert!(url.starts_with("https://"), "{url} in {body}");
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

/// Markup nested past what the builder walks into keeps its text and does
/// not exhaust a native worker's stack (iOS gives secondary threads 512 KiB).
#[test]
fn deeply_nested_markup_keeps_its_text_within_a_small_stack() {
    // About ten thousand elements deep, all of it within `MAX_SOURCE`.
    let html = format!(
        "{}deep{}",
        "<div><b><ul><li><table><tr><td>".repeat(1_400),
        "</td></tr></table></li></ul></b></div>".repeat(1_400)
    );
    assert!(html.len() < MAX_SOURCE);
    let text = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || project(&html, true, None).preferred.plain_text())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(text.trim(), "deep");
}
