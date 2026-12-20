use super::*;
use crate::test_support::{
    archive,
    workspace::{course, created, Fixture},
};
#[test]
fn cross_platform_names_and_zip_extension_remain_compatible() {
    assert_eq!(safe_name("OOP 1B: A/B?", "x"), "OOP 1B_ A_B_");
    assert_eq!(safe_name(" .. ", "x"), "x");
    assert_eq!(safe_name("..hidden", "x"), "hidden");
    let directory = Path::new("/tmp/Report 3");
    assert_eq!(zip_file_name("", directory), "Report 3.zip");
    assert_eq!(zip_file_name("24B12345", directory), "24B12345.zip");
    assert_eq!(zip_file_name("a.ZIP", directory), "a.ZIP");
}

#[test]
fn creates_once_and_preserves_existing_student_files() {
    let fixture = Fixture::new("create");
    let source = fixture.0.join("handout.txt");
    fs::write(&source, "instructions").unwrap();
    let service = Workspaces::new(fixture.0.clone());
    let created = service
        .create(
            &course(),
            "assignment-1".into(),
            "OOP 1B: A/B?".into(),
            "# Brief".into(),
            vec![Attachment {
                path: source.to_string_lossy().into_owned(),
                name: "handout.txt".into(),
            }],
        )
        .unwrap();
    let own = PathBuf::from(&created.path).join("student.txt");
    fs::write(&own, "keep").unwrap();
    let reopened = service
        .create(
            &course(),
            "assignment-1".into(),
            "renamed".into(),
            "replacement".into(),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(created.path, reopened.path);
    assert_eq!(fs::read_to_string(own).unwrap(), "keep");
    assert_eq!(created.name, "OOP 1B_ A_B_");
    // An inaccessible folder must not look like an empty one or prompt
    // creation of a second workspace for the same assignment.
    let submit = Path::new(&created.path).join(SUBMIT_DIR);
    fs::remove_dir(submit).unwrap();
    assert!(matches!(
        service.find(&course(), "assignment-1"),
        Err(WorkspaceError::Storage(_))
    ));
    assert!(matches!(
        service.prepare_upload(&created.path, "assignment-1"),
        Err(HandInError::Workspace(WorkspaceError::Storage(_)))
    ));
    assert!(service
        .create(
            &course(),
            "assignment-1".into(),
            "new".into(),
            String::new(),
            vec![]
        )
        .is_err());
}

#[cfg(unix)]
#[test]
fn a_partial_scan_cannot_make_a_workspace_eligible_for_cleanup() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new("incomplete-cleanup");
    let service = Workspaces::new(fixture.0.clone());
    let workspace = created(&service, "a1");
    let root = PathBuf::from(&workspace.path);
    let submit = root.join(SUBMIT_DIR);
    let report = submit.join("report.txt");
    fs::write(&report, "recent work").unwrap();
    let old = SystemTime::now() - STALE_AFTER - Duration::from_secs(60);
    for path in [
        root.join(META),
        root.join(BRIEF),
        submit.clone(),
        root.clone(),
    ] {
        fs::File::open(path).unwrap().set_modified(old).unwrap();
    }
    // Allow enumeration but deny the metadata lookup of the recent file.
    fs::set_permissions(&submit, fs::Permissions::from_mode(0o444)).unwrap();
    let last = last_change(&root);
    let removed = service.clean();
    fs::set_permissions(&submit, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(last.is_none());
    assert_eq!(removed.unwrap(), 0);
    assert_eq!(fs::read_to_string(&report).unwrap(), "recent work");
    fs::File::open(&report).unwrap().set_modified(old).unwrap();
    assert_eq!(service.clean().unwrap(), 1);
}

#[test]
fn archive_paths_cannot_escape_and_junk_is_ignored() {
    let fixture = Fixture::new("unpack");
    let source = fixture.0.join("src.zip");
    archive(
        &source,
        &[
            ("problem/Main.java", "class Main {}"),
            ("__MACOSX/problem/._Main.java", "x"),
            ("../evil", "x"),
        ],
    );
    let output = fixture.0.join("output");
    fs::create_dir_all(&output).unwrap();
    unpack(&source, &output, "src").unwrap();
    assert_eq!(
        fs::read_to_string(output.join("problem/Main.java")).unwrap(),
        "class Main {}"
    );
    assert!(!fixture.0.join("evil").exists());
    assert!(!output.join("__MACOSX").exists());

    let loose = fixture.0.join("loose.zip");
    archive(&loose, &[("a.txt", "a"), ("b.txt", "b")]);
    unpack(&loose, &output, "loose").unwrap();
    assert!(output.join("loose/a.txt").is_file());
}

#[test]
fn submission_archive_is_recursive_and_skips_symlinks() {
    let fixture = Fixture::new("pack");
    let submit = fixture.0.join("submit");
    fs::create_dir_all(submit.join("src")).unwrap();
    fs::write(submit.join("report.pdf"), "pdf").unwrap();
    fs::write(submit.join("src/Main.java"), "java").unwrap();
    fs::write(submit.join(".DS_Store"), "junk").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(fixture.0.join("outside"), submit.join("linked")).unwrap();
    let output = fixture.0.join("out.zip");
    pack(&submit, &output).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
    let mut names: Vec<_> = (0..zip.len())
        .map(|index| zip.by_index(index).unwrap().name().unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["report.pdf", "src/", "src/Main.java"]);
}

#[cfg(unix)]
#[test]
fn workspace_validation_rejects_symlinked_or_outside_paths() {
    let fixture = Fixture::new("validation");
    let service = Workspaces::new(fixture.0.clone());
    let created = created(&service, "assignment-1");
    let link = fixture.0.join("link");
    std::os::unix::fs::symlink(&created.path, &link).unwrap();
    assert!(service.workspace_path(&link.to_string_lossy()).is_err());
    assert!(service
        .workspace_path(&fixture.0.to_string_lossy())
        .is_err());
}

#[test]
fn upload_reads_only_the_matching_assignments_submit_files_and_supports_zip() {
    use base64::Engine;
    let fixture = Fixture::new("upload");
    let service = Workspaces::new(fixture.0.clone());
    let workspace = created(&service, "a1");
    let root = PathBuf::from(&workspace.path);
    fs::write(root.join("private.txt"), "not for submission").unwrap();
    fs::write(root.join("submit/report.txt"), "my report").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let submit = root.join(SUBMIT_DIR);
        fs::set_permissions(&submit, fs::Permissions::from_mode(0o000)).unwrap();
        let lookup = service.find(&course(), "a1");
        let upload = service.prepare_upload(&workspace.path, "a1");
        fs::set_permissions(&submit, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(lookup.unwrap_err().code(), C::WriteDenied);
        let Err(error) = upload else {
            panic!("incomplete upload")
        };
        assert_eq!(error.code(), C::WriteDenied);
    }
    assert!(service
        .prepare_upload(&workspace.path, "another-assignment")
        .is_err());
    let uploaded = service.prepare_upload(&workspace.path, "a1").unwrap();
    assert_eq!(uploaded.files.len(), 1);
    assert_eq!(uploaded.files[0].name, "report.txt");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(&uploaded.files[0].data)
            .unwrap(),
        b"my report"
    );
    fs::create_dir(root.join("submit/src")).unwrap();
    fs::write(root.join("submit/src/Main.java"), "class Main {}").unwrap();
    assert!(service.prepare_upload(&workspace.path, "a1").is_err());
    service
        .set_submission(&workspace.path, true, "student.zip")
        .unwrap();
    {
        let zip = service.prepare_upload(&workspace.path, "a1").unwrap();
        assert_eq!(zip.files.len(), 1);
        assert_eq!(zip.files[0].name, "student.zip");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&zip.files[0].data)
            .unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert!(archive.by_name("src/Main.java").is_ok());
        assert!(archive.by_name("private.txt").is_err());
    }
    service.set_submission(&workspace.path, false, "").unwrap();
    fs::remove_dir_all(root.join("submit/src")).unwrap();
    fs::File::create(root.join("submit/large.bin"))
        .unwrap()
        .set_len(20 * 1024 * 1024 + 1)
        .unwrap();
    assert!(service.prepare_upload(&workspace.path, "a1").is_err());
}
