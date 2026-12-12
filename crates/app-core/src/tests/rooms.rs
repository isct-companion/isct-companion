//! The lookup's rules over the published table, by fixed real rooms. The file
//! is not in this repository: `ISCT_ROOMS_EXPORT` names a downloaded
//! `rooms.json`, and these are compiled only when it exists (`rooms_export`,
//! `build.rs`).
use super::*;

/// What a compact place shows, and what a detail view adds.
#[test]
fn a_room_shows_its_code_and_a_string_read_in_part_stays_as_printed() {
    let table = Arc::new(published());
    let ja = Rooms::new(table.clone(), ContentLanguage::Ja);
    let en = Rooms::new(table, ContentLanguage::En);
    // Every spelling of one room reads the same, in every language.
    for raw in ["M-374", "Ｍ－３７４ ", "M-374 (H131)"] {
        assert_eq!(ja.label(raw), "M-374");
        assert_eq!(en.label(raw), "M-374");
    }
    // The school's text is added only where it says something else.
    let place = |raw| ja.printed(raw).place.unwrap();
    assert!(!place("Ｍ－３７４").contains("３７４"));
    assert!(place("M-374 (H131)").ends_with(" · M-374 (H131)"));
    assert!(place("W9-324").starts_with("大岡山西9号館"));
    // Several rooms, only when every part is read: one spelling that names
    // two, and parts a separator divides.
    // S8-109 is also a room in すずかけ台, so it carries its building; the
    // code alone may be either.
    assert_eq!(ja.label("S8-108,109"), "S8-108, S8-109 (大岡山南8号館)");
    assert_eq!(ja.label("M-143B、M-102"), "M-143B, M-102");
    for raw in ["W9-324, どこか", "W9", "M112", "S8-109", "オンライン"] {
        let shown = ja.printed(raw);
        assert_eq!((shown.label.as_str(), shown.place), (raw, None));
    }
}

/// What the change notice compares.
#[test]
fn two_spellings_of_one_room_are_one_room_whatever_their_order() {
    let table = published();
    assert!(table.same("M-374", "M-374 (H131)"));
    assert!(table.same("M-143B, M-102", "M-102、M-143B"));
    assert!(!table.same("M-143B, M-102", "M-143B"));
    assert!(!table.same("M-374", "M-102"));
    // Text the table cannot read is compared as text.
    assert!(table.same("どこか", "ど こか"));
    assert!(!table.same("どこか", "M-374"));
}
