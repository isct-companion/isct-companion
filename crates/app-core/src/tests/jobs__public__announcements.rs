use super::*;

#[test]
fn a_validator_is_sent_only_to_the_file_it_came_from() {
    let kept = validator(Format::Legacy, "\"abc\"");
    assert_eq!(etag_for(Some(&kept), Format::Legacy), Some("\"abc\""));
    assert_eq!(etag_for(Some(&kept), Format::Current), None);
    // A validator from before format 2 names no file and is sent nowhere.
    assert_eq!(etag_for(Some("\"abc\""), Format::Legacy), None);
}

/// The demo's network gate lets `HOST` through: both formats must be read
/// from it, or the demo shows no announcements.
#[test]
fn both_formats_are_read_from_the_announcement_host() {
    for url in [URL, LEGACY_URL] {
        let url = reqwest::Url::parse(url).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some(HOST));
    }
}
