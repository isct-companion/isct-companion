use super::*;
use crate::{
    files::storage::{describe, stored_file},
    test_support::root,
};
use std::time::SystemTime;

/// Opening, revealing, copying and sharing a stored file all pass a path
/// from the page through this; only a file below the root gets through.
#[test]
fn stored_file_accepts_only_a_file_under_the_course_folder() {
    let root = root("stored-scope");
    let folder = root.join("2026-3Q").join("CSC.T251");
    fs::create_dir_all(&folder).unwrap();
    let handout = folder.join("handout.pdf");
    fs::write(&handout, "safe").unwrap();
    let outside = root.with_extension("outside");
    fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret.txt");
    fs::write(&secret, "secret").unwrap();
    let text = |path: &Path| path.to_string_lossy().into_owned();

    let stored = stored_file(&root, &text(&handout)).unwrap();
    assert_eq!(stored, crate::files::storage::canonical(&handout).unwrap());
    // On Windows a path Core gives a shell or the command line opens in other
    // programs, so it has no `\\?\`; the `\\?\` spelling releases before
    // handed out still gets through.
    #[cfg(windows)]
    {
        assert!(!text(&stored).starts_with(r"\\?\"), "{stored:?}");
        let verbatim = handout.canonicalize().unwrap();
        assert!(text(&verbatim).starts_with(r"\\?\"), "{verbatim:?}");
        assert_eq!(stored_file(&root, &text(&verbatim)).unwrap(), stored);
    }
    for refused in [
        text(&secret),
        text(
            &folder
                .join("..")
                .join("..")
                .join("..")
                .join(secret.file_name().unwrap()),
        ),
        text(
            &root
                .join("..")
                .join(outside.file_name().unwrap())
                .join("secret.txt"),
        ),
        text(&root),
        text(&folder),
        text(&folder.join("missing.pdf")),
        "2026-3Q/CSC.T251/handout.pdf".into(),
    ] {
        assert!(
            stored_file(&root, &refused).is_err(),
            "{refused} must be refused"
        );
    }
}

#[cfg(unix)]
#[test]
fn stored_file_accepts_an_alias_for_the_same_root_without_following_children() {
    use std::os::unix::fs::symlink;

    let actual = root("stored-alias");
    fs::create_dir_all(&actual).unwrap();
    let alias = actual.with_extension("alias");
    symlink(&actual, &alias).unwrap();
    let file = alias.join("handout.txt");
    fs::write(&file, "safe").unwrap();
    assert_eq!(
        stored_file(&alias, &file.to_string_lossy()).unwrap(),
        actual.join("handout.txt").canonicalize().unwrap()
    );

    let outside = actual.with_extension("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret").unwrap();
    symlink(&outside, actual.join("linked")).unwrap();
    assert!(stored_file(&alias, &alias.join("linked/secret.txt").to_string_lossy()).is_err());

    fs::remove_file(alias).unwrap();
}

#[test]
fn binary_preview_is_optional_and_text_preview_is_bounded() {
    let root = root("preview");
    fs::create_dir_all(&root).unwrap();
    let binary = root.join("image.png");
    fs::write(&binary, [0x89, b'P', b'N', b'G', 0xff]).unwrap();
    assert_eq!(
        describe(binary, "url".into(), String::new(), true, true)
            .unwrap()
            .text,
        None
    );
    let large = root.join("large.txt");
    fs::write(
        &large,
        "x".repeat(crate::files::file_preview::MAX_TEXT_BYTES as usize + 1),
    )
    .unwrap();
    assert_eq!(
        describe(large, "url".into(), String::new(), true, true)
            .unwrap()
            .text,
        None
    );
}

fn written_at(path: &Path, modified: SystemTime) {
    fs::write(path, "cache").unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
}

#[test]
fn cleanup_removes_only_stale_complete_material_cache_files() {
    let root = root("cleanup");
    let course = root.join("material/2026-3Q/CSC.T251");
    let current = course.join("materials");
    let legacy = course.join("section-1/materials");
    let notes = course.join("section-1/notes");
    let workspace = root.join("workspace/2026-3Q/CSC.T251/Report 3/materials");
    let nested_notes_materials = course.join("notes/materials");
    let nested_workspace_materials = course.join("workspace/materials");
    for directory in [
        &current,
        &legacy,
        &notes,
        &workspace,
        &nested_notes_materials,
        &nested_workspace_materials,
    ] {
        fs::create_dir_all(directory).unwrap();
    }
    let stale = [
        current.join("one-1234abcd.pdf"),
        legacy.join("two-abcdef12"),
    ];
    for path in &stale {
        written_at(path, SystemTime::UNIX_EPOCH);
    }
    let part = current.join("active-1234abcd.pdf.part");
    let note = notes.join("note.md");
    let workspace_file = workspace.join("user-1234abcd.pdf");
    let nested_note = nested_notes_materials.join("user-1234abcd.pdf");
    let nested_workspace = nested_workspace_materials.join("user-abcdef12.pdf");
    for path in [
        &part,
        &note,
        &workspace_file,
        &nested_note,
        &nested_workspace,
    ] {
        written_at(path, SystemTime::UNIX_EPOCH);
    }
    assert_eq!(clean_materials(&root, 1).unwrap(), 2);
    assert!(stale.iter().all(|path| !path.exists()));
    for kept in [part, note, workspace_file, nested_note, nested_workspace] {
        assert!(kept.exists(), "{}", kept.display());
    }
}

#[test]
fn cleanup_reclaims_stale_partials_of_other_processes_only() {
    let root = root("partials");
    let materials = root.join("material/2026-3Q/CSC.T251/materials");
    fs::create_dir_all(&materials).unwrap();
    let other = std::process::id().wrapping_add(1);
    let orphaned = materials.join(format!("lecture-1234abcd.mp4.part-{other}-3"));
    let recent = materials.join(format!("slides-1234abcd.pdf.part-{other}-4"));
    let own = materials.join(format!("notes-1234abcd.pdf.part-{}-5", std::process::id()));
    written_at(
        &orphaned,
        SystemTime::now() - STALE_PARTIAL_AGE - Duration::from_secs(60),
    );
    written_at(&recent, SystemTime::now());
    written_at(&own, SystemTime::UNIX_EPOCH);
    // A long retention for cached files does not keep orphaned partials.
    assert_eq!(clean_materials(&root, MAX_RETENTION_DAYS).unwrap(), 1);
    assert!(!orphaned.exists());
    assert!(recent.exists());
    assert!(own.exists());
    assert_eq!(
        app_rules::files::names::partial_download_owner("a.pdf.part-42-7"),
        Some(42)
    );
    assert_eq!(
        app_rules::files::names::partial_download_owner("a.pdf.part"),
        None
    );
    assert_eq!(
        app_rules::files::names::partial_download_owner("a.part-x-1"),
        None
    );
}
