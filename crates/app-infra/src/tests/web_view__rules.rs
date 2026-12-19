//! What a view may save, and which attachments it shows.
use super::*;

#[test]
fn a_view_saves_anything_but_an_address_with_credentials() {
    // A view the person looks at may save anything they can browse, and
    // files the page builds itself; never one with embedded credentials.
    let file = "https://files.site.test/file.pdf";
    assert!(download_permitted(file));
    assert!(download_permitted("blob:https://site.test/uuid"));
    assert!(!download_permitted("https://user:secret@example.com/a.pdf"));
}

#[test]
fn only_scriptless_attachments_are_shown_in_place() {
    for mime in [
        "application/pdf",
        "image/png",
        "IMAGE/JPEG",
        "video/mp4",
        "audio/mpeg",
    ] {
        assert!(attachment_shown_in_place(mime), "{mime}");
    }
    // Script would run as the site's origin, or the file reads badly as a
    // page (a notebook as raw JSON): these are saved.
    for mime in [
        "text/html",
        "text/html; charset=utf-8",
        "application/xhtml+xml",
        "image/svg+xml",
        "application/xml",
        "text/xml",
        "application/json",
        "application/x-ipynb+json",
        "text/plain",
        "",
    ] {
        assert!(!attachment_shown_in_place(mime), "{mime}");
    }
}
