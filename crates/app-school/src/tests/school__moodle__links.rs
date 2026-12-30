use super::*;

const WS_FILE: &str =
    "https://lms.s.isct.ac.jp/2025/webservice/pluginfile.php/9/mod_resource/content/2/notes.pdf";
const FILE: &str =
    "https://lms.s.isct.ac.jp/2025/pluginfile.php/9/mod_resource/content/2/notes.pdf";

#[test]
fn file_links_are_stored_without_web_service_path_or_credential() {
    assert_eq!(
        plain_file_url(&format!("{WS_FILE}?forcedownload=1&token=abc")).as_deref(),
        Some(format!("{FILE}?forcedownload=1").as_str())
    );
    assert_eq!(plain_file_url(&format!("{WS_FILE}?token=abc")).as_deref(), Some(FILE));
    // Never another origin, however it looks.
    assert_eq!(
        plain_file_url("https://evil.lms.s.isct.ac.jp/2025/webservice/pluginfile.php/1/x"),
        None
    );
    assert_eq!(
        plain_html(&format!(r#"<img src="{WS_FILE}">"#)),
        format!(r#"<img src="{FILE}">"#)
    );
}
