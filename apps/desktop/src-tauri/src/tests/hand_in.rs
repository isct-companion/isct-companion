use super::*;

/// Dropped files from the first chunk to the upload: only the bytes that come
/// next are taken, startup cleanup spares a copy in progress, only a whole copy
/// is handed on, and nothing stays on disk afterwards.
#[test]
fn a_staged_copy_is_exact_survives_cleanup_and_leaves_nothing() {
    let root = std::env::temp_dir().join(format!("isct-hand-in-test-{}", Uuid::new_v4()));
    let stale = root.join("earlier-process");
    fs::create_dir_all(&stale).unwrap();
    let spec = |name: &str, bytes| StagedFile {
        name: name.into(),
        bytes,
        written: 0,
    };
    let copies = HandInCopies::default();
    let live = root.join(&copies.session);
    let id = copies
        .begin(
            &root,
            vec![spec("a.txt", 10), spec("a.txt", 5), spec("empty", 0)],
        )
        .unwrap();

    copies.append(&id, 0, 0, b"hello ").unwrap();
    // Skipped, repeated, past the declared size, and a file never declared.
    for (index, offset, bytes) in [
        (0, 7, &b"x"[..]),
        (0, 0, b"x"),
        (0, 6, b"Rust!"),
        (3, 0, b"x"),
    ] {
        assert!(copies.append(&id, index, offset, bytes).is_err());
    }
    copies.sweep_dir(&root);
    assert!(!stale.exists());
    copies.append(&id, 0, 6, b"Rust").unwrap();
    copies.append(&id, 1, 0, b"world").unwrap();

    let ready = copies.take_ready(&id).unwrap();
    let files: Vec<_> = ready
        .paths
        .iter()
        .map(|(path, name)| (name.as_str(), fs::read(path).unwrap()))
        .collect();
    assert_eq!(
        files,
        [
            ("a.txt", b"hello Rust".to_vec()),
            ("a.txt", b"world".to_vec()),
            ("empty", Vec::new()),
        ]
    );
    drop(ready.staging);

    let unfinished = copies.begin(&root, vec![spec("b.txt", 6)]).unwrap();
    assert!(copies.take_ready(&unfinished).is_err());
    let cancelled = copies.begin(&root, vec![spec("c.txt", 6)]).unwrap();
    copies.discard(&cancelled);
    assert_eq!(fs::read_dir(&live).unwrap().count(), 0);
    fs::remove_dir_all(&root).unwrap();
}
