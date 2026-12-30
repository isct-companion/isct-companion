//! What an activity page (`mod/*/view.php`) shows: which activity it is, its
//! description and one's own work.
use super::{
    child_elements, collapse_whitespace, config_pattern, markup::Writer, select_all, text_of,
};
use regex::Regex;
use scraper::Html;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::OnceLock};
use url::Url;

/// The page is the activity `cmid` and not a sign-in form.
pub(crate) fn module_page_matches(html: &str, cmid: u64) -> bool {
    let page = Html::parse_document(html);
    let class = format!("cmid-{cmid}");
    !login_form(&page)
        && select_all(page.root_element(), "body")
            .first()
            .is_some_and(|body| body.value().classes().any(|name| name == class))
}

/// The description and module content an activity page shows, as the
/// injected reader collected them (`#intro` plus the folder tree or page box).
pub(crate) fn module_body(html: &str, page_url: &Url, module: &str) -> String {
    let page = Html::parse_document(html);
    let nodes = match module {
        "folder" => "#intro, .foldertree",
        "page" => "#intro, .generalbox",
        _ => "#intro",
    };
    let writer = Writer {
        base: page_url,
        skip: HashSet::new(),
    };
    select_all(page.root_element(), nodes)
        .into_iter()
        .map(|node| writer.inner(*node))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One's own work as an assignment or quiz page shows it, in the raw
/// `assignStatus` row shape: `{cmid, submission, grade, acceptsSubmission}`; the
/// page does not say whether files are how it is handed in (`takesFiles`).
pub(crate) fn page_assign_state(html: &str, cmid: u64, module: &str) -> Option<Value> {
    if !module_page_matches(html, cmid) {
        return None;
    }
    let page = Html::parse_document(html);
    let root = page.root_element();
    match module {
        "assign" => {
            // Read through the classes Moodle puts on the status table cells.
            let table = *select_all(root, ".submissionstatustable").first()?;
            let has = |name: &str| !select_all(table, &format!("td.{name}")).is_empty();
            let submission = if has("submissiongraded") {
                "graded"
            } else if has("submissionstatussubmitted") {
                "submitted"
            } else {
                "open"
            };
            // Released feedback leads with the grade as plain text; without a
            // grade the first row is the grader or a comment, both markup.
            let grade = select_all(root, ".feedback .feedbacktable table tr td")
                .first()
                .filter(|cell| child_elements(**cell).next().is_none())
                .map(|cell| collapse_whitespace(&text_of(*cell)))
                .filter(|text| !text.is_empty() && text != "-");
            // The add/edit button shows only while Moodle takes work from
            // this student: before the cut-off date, late or not.
            let accepts = !select_all(
                root,
                r#"[href*="action=editsubmission"], input[name="action"][value="editsubmission"]"#,
            )
            .is_empty();
            Some(json!({"cmid": cmid, "submission": submission, "grade": grade,
                "acceptsSubmission": accepts}))
        }
        "quiz" => {
            // The attempt box is always on the quiz view page.
            select_all(root, ".quizattempt").first()?;
            // A finished attempt adds completion rows to its summary table,
            // independent of the interface language.
            let finished = select_all(root, "table.quizreviewsummary")
                .into_iter()
                .any(|table| select_all(table, "tr").len() >= 3);
            static PAIR: OnceLock<Option<Regex>> = OnceLock::new();
            let pair = config_pattern(&PAIR, r"(\d[\d.,]*)\s*/\s*(\d[\d.,]*)");
            let grade = finished
                .then(|| {
                    select_all(root, "#feedback h3")
                        .into_iter()
                        .find_map(|heading| {
                            let text = text_of(heading);
                            let captures = pair?.captures(&text)?;
                            Some(format!("{} / {}", &captures[1], &captures[2]))
                        })
                })
                .flatten();
            let submission = if grade.is_some() {
                "graded"
            } else if finished {
                "submitted"
            } else {
                "open"
            };
            Some(json!({"cmid": cmid, "submission": submission, "grade": grade}))
        }
        _ => None,
    }
}

fn login_form(page: &Html) -> bool {
    let root = page.root_element();
    !select_all(root, "input[type=password]").is_empty()
        || select_all(root, "form[action]").iter().any(|form| {
            form.value()
                .attr("action")
                .is_some_and(|action| action.to_ascii_lowercase().contains("login"))
        })
}
