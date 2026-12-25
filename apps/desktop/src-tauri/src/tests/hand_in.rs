use super::*;

fn temp_root() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("isct-hand-in-test-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(name: &str, bytes: u64) -> StagedFile {
    StagedFile {
        name: name.into(),
        bytes,
        written: 0,
    }
}

#[test]
fn chunks_assemble_across_duplicate_names_and_drop_removes_directory() {
    let root = temp_root();
    let copies = HandInCopies::default();
    let id = copies
        .begin(&root, vec![spec("report.pdf", 10), spec("report.pdf", 5)])
        .unwrap();
    let copy_dir = root.join(&copies.session).join(&id);
    assert!(copy_dir.is_dir());

    copies.append(&id, 0, 0, b"hello ").unwrap();
    copies.append(&id, 0, 6, b"Rust").unwrap();
    copies.append(&id, 1, 0, b"world").unwrap();

    let ready = copies.take_ready(&id).unwrap();
    assert_eq!(ready.paths.len(), 2);
    assert_eq!(ready.paths[0].1, "report.pdf");
    assert_eq!(ready.paths[1].1, "report.pdf");
    assert_ne!(ready.paths[0].0, ready.paths[1].0);
    assert_eq!(fs::read(&ready.paths[0].0).unwrap(), b"hello Rust");
    assert_eq!(fs::read(&ready.paths[1].0).unwrap(), b"world");

    drop(ready.staging);
    assert!(!copy_dir.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wrong_offset_overrun_and_unfinished_copies_are_refused() {
    let root = temp_root();
    let copies = HandInCopies::default();
    let id = copies.begin(&root, vec![spec("notes.txt", 6)]).unwrap();

    assert!(copies.append(&id, 0, 1, b"a").is_err());
    assert!(copies.append(&id, 0, 0, b"1234567").is_err());
    copies.append(&id, 0, 0, b"123").unwrap();
    assert!(copies.append(&id, 0, 0, b"456").is_err());
    assert!(copies.append(&id, 0, 3, b"4567").is_err());
    assert!(copies.take_ready(&id).is_err());

    copies.discard(&id);
    copies.discard(&id);
    assert!(!root.join(&copies.session).join(&id).exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn sweep_removes_other_sessions_only() {
    let root = temp_root();
    let stale = root.join(Uuid::new_v4().to_string());
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("0"), b"old").unwrap();

    let copies = HandInCopies::default();
    let live_id = copies.begin(&root, vec![spec("empty.txt", 0)]).unwrap();
    let live = root.join(&copies.session).join(&live_id);
    assert!(live.join("0").is_file());

    copies.sweep_dir(&root);

    assert!(!stale.exists());
    assert!(live.is_dir());
    copies.discard(&live_id);
    assert!(!live.exists());
    let _ = fs::remove_dir_all(&root);
}
