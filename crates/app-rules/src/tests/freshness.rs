use super::*;

#[test]
fn run_sources_never_keep_query_strings() {
    let url = url::Url::parse(
        "https://lms.s.isct.ac.jp/2025/lib/ajax/service.php?sesskey=SECRET&info=core",
    )
    .unwrap();
    assert_eq!(
        source_of_url(&url),
        "lms.s.isct.ac.jp/2025/lib/ajax/service.php"
    );
}
