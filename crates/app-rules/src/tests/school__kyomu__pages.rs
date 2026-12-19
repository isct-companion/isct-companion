use super::*;
use url::Url;

/// The pages a read may fetch are a closed list, matched without regard to
/// case as the school's IIS does (the menu's own links use lower-case
/// escapes); a page of another programme is not guessed.
#[test]
fn only_the_listed_pages_are_approved_in_any_case() {
    for page in &PAGES {
        for path in page.paths() {
            assert_eq!(expected_kind(&path.to_lowercase()), Some(page.kind));
        }
    }
    let grades = Url::parse(&page_url("grades").unwrap()).unwrap();
    assert_eq!(
        expected_kind(&grades.path().replace("PID2_0", "PID2_5")),
        None
    );
    assert_eq!(expected_kind(Url::parse(STUDENT_TOP).unwrap().path()), None);
}
