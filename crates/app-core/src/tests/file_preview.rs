use super::*;

#[test]
fn a_file_on_disk_is_sniffed_and_an_unreadable_one_opens_elsewhere() {
    let dir = crate::test_support::made_folder("core-preview");
    let file = dir.join("0f7a3c2e-cached");
    std::fs::write(&file, "# Heading\n").unwrap();
    // A cached past exam has a generated name; the upload's name decides.
    assert_eq!(
        viewer_of_file(&file, "notes.md", Some("text/plain")),
        Viewer::Markdown
    );
    assert_eq!(viewer_of_file(&file, "0f7a3c2e-cached", None), Viewer::Text);
    assert_eq!(
        viewer_of_file(&dir.join("gone.md"), "gone.md", None),
        Viewer::External
    );
}
