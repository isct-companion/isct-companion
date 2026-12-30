//! One's own work on an assignment or quiz, as the LMS shows it.
use super::{
    child_elements, collapse_whitespace, config_pattern, module_page_matches, select_all, text_of,
};
use app_rules::school::lms::AssignState;
use regex::Regex;
use scraper::{ElementRef, Html};
use std::sync::OnceLock;

/// The activities one hands work in to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkKind {
    Assignment,
    Quiz,
}

impl WorkKind {
    pub(crate) fn of_module(module: &str) -> Option<Self> {
        match module {
            "assign" => Some(Self::Assignment),
            "quiz" => Some(Self::Quiz),
            _ => None,
        }
    }

    /// Moodle's name of the activity type, as its page's path has it.
    pub(crate) const fn module(self) -> &'static str {
        match self {
            Self::Assignment => "assign",
            Self::Quiz => "quiz",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Progress {
    Open,
    Submitted,
    Graded,
}

impl Progress {
    const fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Submitted => "submitted",
            Self::Graded => "graded",
        }
    }

    /// The state the app keeps of the work; text longer than a grade is none.
    pub(crate) fn with_grade(self, grade: Option<String>) -> AssignState {
        let grade = grade
            .map(|grade| grade.trim().to_owned())
            .filter(|grade| !grade.is_empty() && grade.chars().count() <= 80);
        AssignState {
            submission: self.name().to_owned(),
            grade,
            accepts_submission: None,
            takes_files: None,
        }
    }
}

/// One's own work as the page of activity `cmid` shows it. The page does not
/// say whether files are how it is handed in (`takes_files`).
pub(crate) fn page_work_state(html: &str, cmid: u64, kind: WorkKind) -> Option<AssignState> {
    if !module_page_matches(html, cmid) {
        return None;
    }
    let page = Html::parse_document(html);
    match kind {
        WorkKind::Assignment => assignment_page_state(page.root_element()),
        WorkKind::Quiz => quiz_page_state(page.root_element()),
    }
}

fn assignment_page_state(root: ElementRef<'_>) -> Option<AssignState> {
    // Read through the classes Moodle puts on the status table cells.
    let table = *select_all(root, ".submissionstatustable").first()?;
    let has = |name: &str| !select_all(table, &format!("td.{name}")).is_empty();
    let progress = if has("submissiongraded") {
        Progress::Graded
    } else if has("submissionstatussubmitted") {
        Progress::Submitted
    } else {
        Progress::Open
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

    Some(AssignState {
        accepts_submission: Some(accepts),
        ..progress.with_grade(grade)
    })
}

fn quiz_page_state(root: ElementRef<'_>) -> Option<AssignState> {
    // The attempt box is always on the quiz view page.
    select_all(root, ".quizattempt").first()?;
    // A finished attempt adds completion rows to its summary table,
    // independent of the interface language.
    let finished = select_all(root, "table.quizreviewsummary")
        .into_iter()
        .any(|table| select_all(table, "tr").len() >= 3);
    if !finished {
        return Some(Progress::Open.with_grade(None));
    }

    static PAIR: OnceLock<Option<Regex>> = OnceLock::new();
    let pair = config_pattern(&PAIR, r"(\d[\d.,]*)\s*/\s*(\d[\d.,]*)");
    let grade = select_all(root, "#feedback h3")
        .into_iter()
        .find_map(|heading| {
            let text = text_of(heading);
            let captures = pair?.captures(&text)?;
            Some(format!("{} / {}", &captures[1], &captures[2]))
        });
    let progress = if grade.is_some() {
        Progress::Graded
    } else {
        Progress::Submitted
    };
    Some(progress.with_grade(grade))
}
