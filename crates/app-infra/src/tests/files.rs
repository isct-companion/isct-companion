use super::*;

/// Backups, reminder history and an AI client's settings are not in the course
/// folder: a refusal there once told the person to choose another one.
#[cfg(unix)]
#[test]
fn a_refused_write_keeps_the_old_file_and_names_no_course_folder() {
    use std::os::unix::fs::PermissionsExt;
    let folder = test_support::made_folder("refused");
    let file = folder.join("state.json");
    durable_replace(&file, b"old").unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let refused = durable_replace(&file, b"new");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let text = failure_text(&refused.unwrap_err());
    assert!(text.contains("refused access to this file"), "{text}");
    assert!(!text.contains("course folder"), "{text}");
    assert_eq!(fs::read(&file).unwrap(), b"old");
}
