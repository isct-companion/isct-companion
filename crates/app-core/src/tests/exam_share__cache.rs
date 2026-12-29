use super::*;

async fn put_copy(
    owner: &Path,
    id: &str,
    file_name: &str,
    downloaded: bool,
    modified: SystemTime,
) -> PathBuf {
    let folder = owner.join(id);
    fs::create_dir_all(&folder).unwrap();
    let cached = Cached {
        document: serde_json::from_value(serde_json::json!({
            "id": id, "subjects": [], "teachers": [], "allTeachers": false,
            "academicYear": null, "occasion": null, "occasionText": "",
            "occasionNumber": 0, "variant": "", "role": null, "roleText": "",
            "note": null, "fileName": file_name, "fileType": "text/plain",
            "pairKey": null,
        }))
        .unwrap(),
        updated_at: 0,
        downloaded,
        file: uuid::Uuid::new_v4(),
    };
    let payload = file_path(&folder, &cached).unwrap();
    let mut file = fs::File::create(&payload).unwrap();
    std::io::Write::write_all(&mut file, b"Local text").unwrap();
    file.set_modified(modified).unwrap();
    save_metadata(&folder, &cached).await.unwrap();
    payload
}

#[tokio::test]
async fn stale_exam_copies_are_unavailable_and_maintenance_keeps_recent_downloads() {
    let root = crate::test_support::folder("exam-cache");
    let owner = root.join("account");
    let now = SystemTime::now();
    let stale =
        put_copy(&owner, "stale", "stale.txt", true, now - Duration::from_secs(31 * 86_400)).await;
    let current =
        put_copy(&owner, "current", "current.MD", true, now - Duration::from_secs(29 * 86_400))
            .await;
    let preview =
        put_copy(&owner, "preview", "preview.txt", false, now - Duration::from_secs(25 * 3_600))
            .await;
    let opened =
        put_copy(&owner, "retained", "retained.bat", false, now - Duration::from_secs(23 * 3_600))
            .await;
    let orphan = owner.join("interrupted").join("partial.txt");
    fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    let file = fs::File::create(&orphan).unwrap();
    file.set_modified(now - Duration::from_secs(25 * 3_600))
        .unwrap();
    drop(file);
    let upload = root.join("account.pending-upload.json");
    fs::write(&upload, b"pending publication").unwrap();

    assert!(cache_file(stale.parent().unwrap()).await.unwrap().is_none());
    let available = downloads(&owner, ContentLanguage::En).await.unwrap();
    assert_eq!(
        available
            .iter()
            .map(|document| document.id.as_str())
            .collect::<Vec<_>>(),
        ["current"]
    );

    let opened_folder = opened.parent().unwrap();
    assert!(matches!(retain(opened_folder, &current).await, Err(ExamError::NotFound)));
    assert!(matches!(export_name(opened_folder, &current).await, Err(ExamError::NotFound)));
    assert!(retain(opened_folder, &opened).await.unwrap());
    assert!(!retain(opened_folder, &opened).await.unwrap());
    // The uploader names the file; only its validated type picks what an
    // exported copy may run as.
    assert_eq!(export_name(opened_folder, &opened).await.unwrap(), "retained.bat.txt");

    // Another application gets it under that name, and cannot write into it.
    let named = named_copy(opened_folder, &opened).await.unwrap();
    assert_eq!(named.file_name().unwrap(), "retained.bat.txt");
    assert!(fs::metadata(&named).unwrap().permissions().readonly());
    assert_eq!(named_copy(opened_folder, &opened).await.unwrap(), named);
    let replaced = opened_folder.join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&replaced).unwrap();
    fs::write(replaced.join("old.txt"), b"An earlier version").unwrap();

    let folder = current.parent().unwrap();
    assert_eq!(export_name(folder, &current).await.unwrap(), "current.MD");
    let cached = cache_file(folder).await.unwrap().unwrap();
    // The opened copy carries the same name, for the phones' Share.
    let opened_copy = local(folder, cached, true, None, ContentLanguage::En)
        .await
        .unwrap();
    assert_eq!(opened_copy.export_name, "current.MD");
    clean_root(&root, now + Duration::from_secs(2 * 86_400)).unwrap();

    assert!(current.is_file(), "opening a surviving download renews its lifetime");
    assert!(opened.is_file(), "retaining an open preview keeps its bytes");
    assert!(named.is_file() && !replaced.exists());
    assert_eq!(
        downloads(&owner, ContentLanguage::En)
            .await
            .unwrap()
            .into_iter()
            .map(|document| document.id)
            .collect::<Vec<_>>(),
        ["current", "retained"]
    );
    assert_eq!(
        fs::read(&upload).unwrap(),
        b"pending publication",
        "cleanup does not touch pending uploads"
    );
    assert!(!stale.exists() && !preview.exists() && !orphan.exists());
}
