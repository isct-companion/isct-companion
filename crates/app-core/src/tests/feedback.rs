use super::*;

#[test]
fn the_link_carries_the_ui_language_the_service_knows_and_drops_any_other() {
    let url = url::Url::parse(&form_url(
        Topic::General,
        "1.4.3 (2)",
        "iPhone 16 · iOS 26",
        "zh-Hans",
    ))
    .unwrap();
    assert_eq!(url.as_str().split('?').next().unwrap(), FORM);
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    assert_eq!(
        query,
        [
            ("version", "1.4.3 (2)"),
            ("device", "iPhone 16 · iOS 26"),
            ("lang", "zh")
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
    // A language the service does not pass on is left out: the browser's own applies.
    for other in ["fr", "", "ja_JP"] {
        let lang = url::Url::parse(&form_url(Topic::General, "1", "Mac", other))
            .unwrap()
            .query_pairs()
            .find(|(name, _)| name == "lang")
            .map(|(_, value)| value.into_owned());
        assert_eq!(lang.as_deref(), (other == "ja_JP").then_some("ja"));
    }
    // A data report is the same form, told apart by its kind.
    let report = url::Url::parse(&form_url(Topic::Data, "1", "Mac", "ja")).unwrap();
    assert_eq!(report.as_str().split('?').next().unwrap(), FORM);
    assert!(report
        .query_pairs()
        .any(|(name, value)| name == "type" && value == "data"));
}
