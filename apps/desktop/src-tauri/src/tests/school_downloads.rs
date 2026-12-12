use super::*;

#[cfg(target_os = "macos")]
#[test]
fn download_destinations_stay_directly_in_the_download_folder() {
    let downloads = Path::new("/Users/student/Downloads");
    assert!(download_destination_ok(
        &downloads.join("Lecture 1 (2).pptx"),
        downloads
    ));
    for bad in [
        "/Users/student/Downloads/../.zshrc",
        "/Users/student/Downloads/nested/file.docx",
        "/Users/student/Desktop/file.docx",
        "/Users/student/Downloads/line\nbreak.pdf",
        "/Users/student/Downloads/back\\slash.pdf",
        "/Users/student/Downloads",
    ] {
        assert!(!download_destination_ok(Path::new(bad), downloads));
    }
}

/// The folder comes from the person's Save As dialog.
#[cfg(target_os = "windows")]
#[test]
fn downloads_go_to_any_folder_the_person_chose() {
    for chosen in [
        r"C:\Users\student\Downloads\Lecture 1 (2).pptx",
        r"C:\Users\student\Desktop\file.pdf",
        r"D:\Courses\2026\file.pdf",
    ] {
        assert!(download_destination_ok(Path::new(chosen)));
    }
    for bad in [
        "",
        "file.pdf",
        r"D:\",
        "C:\\Users\\student\\line\nbreak.pdf",
    ] {
        assert!(!download_destination_ok(Path::new(bad)));
    }
}
