use super::*;
use app_local::{
    files::{
        materials::{is_material_cache_name, material_name},
        storage::component,
    },
    test_support::{archive, enrolled, root, store},
};
#[cfg(unix)]
use app_rules::views::course_detail::CourseKey;
use serde_json::json;
#[cfg(unix)]
fn course() -> CourseKey {
    CourseKey {
        term: "2026-3Q".into(),
        course: "CSC.T251".into(),
    }
}

#[test]
fn url_paths_and_names_preserve_the_desktop_contract() {
    for value in ["..", ".", "x/y", "x\\y", "", "../../notes"] {
        assert!(component(value).is_err());
    }
    assert!(component("2026-3Q").is_ok());
    assert!(component("CSC.T251").is_ok());
    let japanese = material_name(&Url::parse("https://lms.s.isct.ac.jp/2025/pluginfile.php/224957/mod_resource/content/1/01%E5%9B%9E%E7%9B%AE%20SW-0%20v6.pdf").unwrap());
    assert!(japanese.starts_with("01回目 SW-0 v6-") && japanese.ends_with(".pdf"));
    assert_ne!(
        material_name(&Url::parse("https://lms.s.isct.ac.jp/2025/pluginfile.php/1/a.pdf").unwrap()),
        material_name(&Url::parse("https://lms.s.isct.ac.jp/2025/pluginfile.php/2/a.pdf").unwrap())
    );
    assert!(matches!(
        lms_resource_url("https://lms.s.isct.ac.jp/2025/mod/resource/view.php?id=42"),
        Some((_, LmsResourceKind::View { cmid: 42, .. }))
    ));
    assert!(!safe_external_url("https://user:secret@example.test/file"));
}

/// Every source has an answer, and what is not a file to fetch is decided
/// without a request: the downloader here has no school session, so a
/// request would end in a failure instead of the answer asserted.
#[tokio::test]
async fn cached_hit_missing_and_pages_do_not_reach_the_school() {
    let root = root("cache");
    let store = store("cache");
    let service = CourseMaterials::new(store.clone(), root.clone(), Downloader::default());
    let (id, folder) = enrolled(&store);
    let open = |source: &str| {
        let (service, id, source) = (service.clone(), id.clone(), source.to_owned());
        async move { service.open(id, source, true, false, None).await.unwrap() }
    };
    let invalid = Material::Failed {
        reason: MaterialFailure::Invalid,
        page: None,
    };
    let page = |site, url: &str| Material::Page { site, url: url.into() };

    // LMS activities that are not files open as their LMS page: an LTI tool
    // (the course survey), a forum, a feedback, a module Core has never
    // seen, and an activity address without an id.
    for source in [
        "https://lms.s.isct.ac.jp/2025/mod/ltifmane/view.php?id=150975",
        "https://lms.s.isct.ac.jp/2025/mod/forum/view.php?id=140001",
        "https://lms.s.isct.ac.jp/2025/mod/feedback/view.php?id=140002",
        "https://lms.s.isct.ac.jp/2025/mod/hvp/view.php?id=140003",
        "https://lms.s.isct.ac.jp/2025/mod/resource/view.php",
    ] {
        assert_eq!(open(source).await, page(SchoolSite::ScienceLms, source));
    }
    // A link to a school site with an adapter opens in its signed-in view;
    // the same host over HTTP would be refused there, so it is no page.
    let syllabus = "https://syllabus.s.isct.ac.jp/courses/2025/4/0-904-342300-0-0/202503924";
    assert_eq!(open(syllabus).await, page(SchoolSite::Syllabus, syllabus));
    assert_eq!(open(&syllabus.replacen("https", "http", 1)).await, invalid);
    let video = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    assert_eq!(open(video).await, Material::External { url: video.into() });
    for corrupt in [
        "",
        "lecture slides",
        "javascript:alert(1)",
        "file:///etc/hosts",
    ] {
        assert_eq!(open(corrupt).await, invalid, "{corrupt:?}");
    }
    // A `mod/url` resolved before keeps what it resolved to: a school site
    // with an adapter is its page, anything else an outside page.
    let forms = "https://forms.office.com/r/AbCdEf1234";
    for (cmid, resolved, expected) in [
        (140010, syllabus, page(SchoolSite::Syllabus, syllabus)),
        (140011, forms, Material::External { url: forms.into() }),
    ] {
        let source = format!("https://lms.s.isct.ac.jp/2025/mod/url/view.php?id={cmid}");
        app_local::test_support::seed(
            &store,
            "lms_items",
            &json!({
                "id":format!("m{cmid}"),"cmid":cmid,"module":"url","url":source,"resourceUrl":resolved,
                "source":{"provider":"lms"},"updatedBy":"lms"
            }),
        );
        assert_eq!(open(&source).await, expected);
    }
    // So does a folder read before, unless one of its files is no LMS file:
    // then the LMS is asked, which nobody is signed in to here.
    let slides = "https://lms.s.isct.ac.jp/2025/pluginfile.php/5/slides.pdf";
    for (cmid, file) in [(140020, slides), (140021, forms)] {
        let source = format!("https://lms.s.isct.ac.jp/2025/mod/folder/view.php?id={cmid}");
        app_local::test_support::seed(
            &store,
            "lms_items",
            &json!({
                "id":format!("m{cmid}"),"cmid":cmid,"module":"folder","url":source,
                "folderFiles":[{"name":"slides.pdf","url":file}],
                "source":{"provider":"lms"},"updatedBy":"lms"
            }),
        );
        let page = SchoolWebTarget {
            site: SchoolSite::ScienceLms,
            url: source.clone(),
        };
        let expected = if file == slides {
            Material::Folder {
                files: vec![ResolvedFile {
                    name: "slides.pdf".into(),
                    url: file.into(),
                }],
                page,
            }
        } else {
            Material::Failed {
                reason: MaterialFailure::Login,
                page: Some(page),
            }
        };
        assert_eq!(open(&source).await, expected);
    }
    // A course that is gone has no folder for the file, and the item still
    // opens on its LMS page.
    let file = "https://lms.s.isct.ac.jp/2026/pluginfile.php/3/handout.pdf";
    assert_eq!(
        service
            .open("gone".into(), file.into(), true, false, None)
            .await
            .unwrap(),
        Material::Failed {
            reason: MaterialFailure::Unresolved,
            page: Some(SchoolWebTarget {
                site: SchoolSite::ScienceLms,
                url: file.into(),
            }),
        }
    );

    // The file in the folder the course page names is read without a request.
    let source = "https://lms.s.isct.ac.jp/2026/pluginfile.php/1/readme.txt";
    let url = Url::parse(source).unwrap();
    let path = material_path(&root, &folder, &url).unwrap();
    fs::write(&path, "cached text").unwrap();

    let material = service
        .open(id.clone(), source.into(), true, true, Some(1))
        .await
        .unwrap();
    let Material::Ready { file, .. } = material else {
        panic!("cached material should be ready");
    };
    assert!(file.cached);
    assert_eq!(file.text.as_deref(), Some("cached text"));

    let missing = service
        .open(
            id,
            "https://lms.s.isct.ac.jp/2026/pluginfile.php/2/missing.pdf".into(),
            false,
            false,
            None,
        )
        .await
        .unwrap();
    assert!(matches!(missing, Material::Missing { .. }));
}

/// A downloaded ZIP opens as its files, and each one opens like any other
/// source: extracted next to the archive under a cache name of its own,
/// bounded by the same download limit, without a request.
#[tokio::test]
async fn a_zip_opens_as_its_files_and_each_file_as_a_course_file() {
    let root = root("archive");
    let store = store("archive");
    let service = CourseMaterials::new(store.clone(), root.clone(), Downloader::default());
    let (id, folder) = enrolled(&store);
    let source =
        "https://lms.s.isct.ac.jp/2026/pluginfile.php/7/mod_resource/content/1/OOP-2A-problem.zip";
    let zip = material_path(&root, &folder, &Url::parse(source).unwrap()).unwrap();
    archive(
        &zip,
        &[
            ("OOP-2A/README.md", "# 2A"),
            ("OOP-2A/Main.java", "class Main {}"),
        ],
    );

    let Material::Archive { file, files, page } = service
        .open(id.clone(), source.into(), true, false, None)
        .await
        .unwrap()
    else {
        panic!("a listable zip opens as an archive");
    };
    assert_eq!(file.path, zip.to_string_lossy());
    assert_eq!(page.url, source);
    assert_eq!(
        files,
        [
            ArchiveFile {
                name: "OOP-2A/Main.java".into(),
                url: format!("{source}#entry=OOP-2A/Main.java"),
                bytes: 13,
            },
            ArchiveFile {
                name: "OOP-2A/README.md".into(),
                url: format!("{source}#entry=OOP-2A/README.md"),
                bytes: 4,
            },
        ]
    );

    let readme = &files[1].url;
    let Material::Ready { file, page } = service
        .open(id.clone(), readme.clone(), true, true, Some(1024))
        .await
        .unwrap()
    else {
        panic!("a file of the archive is ready");
    };
    assert_eq!(page.url, source);
    assert_eq!(file.text.as_deref(), Some("# 2A"));
    let extracted = Path::new(&file.path);
    assert_eq!(extracted.parent(), zip.parent());
    assert!(is_material_cache_name(extracted));
    assert!(file.name.starts_with("README-") && file.name.ends_with(".md"));
    // The extracted file is shown by its own kind, the archive's file name aside.
    assert_eq!(file.viewer, app_rules::files::viewer::Viewer::Markdown);

    assert!(matches!(
        service
            .open(id.clone(), files[0].url.clone(), true, false, Some(4))
            .await
            .unwrap(),
        Material::TooLarge { bytes: 13, .. }
    ));
    let gone = archive_entry_source(source, "OOP-2A/gone.txt");
    assert!(matches!(
        service
            .open(id.clone(), gone, true, false, None)
            .await
            .unwrap(),
        Material::Failed {
            reason: MaterialFailure::Unresolved,
            ..
        }
    ));
    // Names keep Japanese and spaces through the source.
    let named = archive_entry_source(source, "第1回/課題 1.pdf");
    assert_eq!(archive_entry(&named), Some((source.to_owned(), "第1回/課題 1.pdf".to_owned())));

    // An archive too big to show as a folder is the file itself.
    let many = "https://lms.s.isct.ac.jp/2026/pluginfile.php/8/many.zip";
    let names: Vec<String> = (0..=1000).map(|n| format!("f{n}.txt")).collect();
    archive(
        &material_path(&root, &folder, &Url::parse(many).unwrap()).unwrap(),
        &names
            .iter()
            .map(|name| (name.as_str(), ""))
            .collect::<Vec<_>>(),
    );
    assert!(matches!(
        service
            .open(id, many.into(), true, false, None)
            .await
            .unwrap(),
        Material::Ready { .. }
    ));
}

#[test]
fn stored_folders_validate_every_file_and_fetch_errors_keep_wire_reasons() {
    let file = |name: &str, url: &str| FolderFile {
        name: name.into(),
        url: url.into(),
    };
    let one = file("one", "https://lms.s.isct.ac.jp/2026/pluginfile.php/1/one.pdf");
    let two = file("two", "https://lms.s.isct.ac.jp/2026/pluginfile.php/2/two.pdf");
    assert_eq!(stored_folder_files(&[one.clone(), two]).unwrap().len(), 2);
    let bad = file("bad", "https://example.test/two.pdf");
    assert!(stored_folder_files(&[one, bad]).is_none());
    // The desktop file card reads these wire names.
    assert_eq!(serde_json::to_value(failure_of(FetchError::Login)).unwrap(), "login");
    assert_eq!(serde_json::to_value(failure_of(FetchError::WriteDenied)).unwrap(), "denied");
    assert_eq!(bounded_download_limit(Some(0)), Some(1));
    assert_eq!(bounded_download_limit(Some(u64::MAX)), Some(MAX_AUTO_DOWNLOAD_BYTES));
    assert_eq!(bounded_download_limit(None), None);
    assert!(is_material_cache_name(Path::new("foo.bar-12345678")));
    assert!(is_material_cache_name(Path::new("foo.bar-12345678.pdf")));
    assert!(!is_material_cache_name(Path::new("README-12345678.part-10-2")));
}

/// Controlled folder access refuses creating the course folder in Documents
/// as a read-only parent does. The refusal must reach the file card as
/// `Denied`, and creating it must succeed once the user allows the app.
#[cfg(unix)]
#[test]
fn a_refused_course_folder_is_denied_and_works_after_access_is_allowed() {
    use std::os::unix::fs::PermissionsExt;
    let parent = root("denied");
    fs::create_dir_all(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
    let root = parent.join("IsctCompanion");
    let url = Url::parse("https://lms.s.isct.ac.jp/2026/pluginfile.php/1/a.pdf").unwrap();
    let refused = material_path(&root, &course(), &url);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
    let Err(MaterialError::Denied(message)) = refused else {
        panic!("a refused course folder must be reported as denied: {refused:?}");
    };
    assert!(message.contains("choose another course folder"));
    assert!(material_path(&root, &course(), &url).is_ok());
}
