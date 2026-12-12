use super::*;

#[test]
fn text_merges_by_line_and_keeps_mine_where_both_changed() {
    let base = "a {}\nb {}\nc {}\nd {}\ne {}\n";
    let mine = "a { mine }\nb {}\nc {}\nd { mine }\ne {}\n";
    let theirs = "a {}\nb {}\nnew {}\nc {}\nd { theirs }\ne {}\nf {}";
    let merged = merge_text(base, mine, theirs);
    assert_eq!(
        merged.text,
        "a { mine }\nb {}\nnew {}\nc {}\nd { mine }\ne {}\nf {}"
    );
    assert_eq!(merged.conflicts, 1);
    // The other way round only the place both changed differs.
    let other = merge_text(base, theirs, mine);
    assert_eq!(
        other.text,
        merged.text.replace("d { mine }", "d { theirs }")
    );
    // A side that changed nothing takes the other whole.
    for (a, b) in [(base, mine), (mine, base), (mine, mine)] {
        let merged = merge_text(base, a, b);
        assert_eq!((merged.text.as_str(), merged.conflicts), (mine, 0));
    }
}

/// The app's longest sheet, edited by a person at both ends while an update
/// changes its middle.
#[test]
fn an_update_of_a_built_in_sheet_reaches_the_persons_version_of_it() {
    let base = crate::school_browser::presets::of_site(crate::lifecycle::SchoolSite::Kyomu)
        .unwrap()
        .css;
    let mine = format!("/* mine */\n{base}/* mine too */\n");
    let half = base[..base.len() / 2].rfind('\n').unwrap() + 1;
    let updated = format!("{}.update {{}}\n{}", &base[..half], &base[half..]);
    let merged = merge_text(base, &mine, &updated);
    assert_eq!(
        merged.text,
        format!("/* mine */\n{updated}/* mine too */\n")
    );
    assert_eq!(merged.conflicts, 0);
}

/// A Windows checkout ends the app's sheet's lines with CRLF while a copy
/// saved on a Mac has LF: two edits apart must still merge, and line breaks
/// alone are no edit.
#[test]
fn line_breaks_of_another_system_are_no_change() {
    let base = "a {}\nb {}\nc {}\nd {}\n";
    let mine = "a { mine }\nb {}\nc {}\nd {}\n";
    let theirs = "a {}\r\nb {}\r\nc {}\r\nd { theirs }\r\n";
    let merged = merge_text(base, mine, theirs);
    assert_eq!(merged.text, "a { mine }\nb {}\nc {}\nd { theirs }\n");
    assert_eq!(merged.conflicts, 0);
    let merged = merge_text(
        base,
        &mine.replace('\n', "\r\n"),
        &base.replace('\n', "\r\n"),
    );
    assert_eq!((merged.text.as_str(), merged.conflicts), (mine, 0));
}
