use super::*;
use std::time::{Duration, SystemTime};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = crate::test_support::made_folder("isct-files");
        Self(crate::storage::canonical(&path).unwrap())
    }

    fn files(&self) -> CourseFiles {
        CourseFiles::new(
            DataStore::initialize_dir(self.0.join("data")).unwrap().0,
            Downloader::default(),
        )
    }
}

// The choice outlives the process, whichever entry to Core made it; taking it
// back returns to the platform's folder, and a damaged choice is an error, not
// a silent move to another folder.
#[test]
fn the_picked_folder_holds_until_it_is_taken_back() {
    let folder = Folder::new();
    let own = folder.0.join("own");
    let picked = folder.0.join("picked");
    fs::create_dir_all(&picked).unwrap();
    {
        let files = folder.files();
        assert!(files.root().is_err());
        files.start(own.clone()).unwrap();
        assert_eq!(files.root().unwrap(), own);
        assert!(files.choose(Some(&picked)).unwrap().custom);
        assert_eq!(files.root().unwrap(), picked);
    }
    // A folder picked on Windows before Core gave plain paths was saved in
    // the `\\?\` spelling; it reads back as the plain one.
    #[cfg(windows)]
    {
        let verbatim = picked.canonicalize().unwrap();
        assert_ne!(verbatim, picked);
        let choice = folder.files().choice();
        fs::write(choice, serde_json::to_string(&verbatim).unwrap()).unwrap();
    }
    let files = folder.files();
    files.start(own.clone()).unwrap();
    assert_eq!(files.info().unwrap().root, picked);
    let back = files.choose(None).unwrap();
    assert_eq!((back.root, back.custom), (own.clone(), false));
    fs::write(files.choice(), "not a path").unwrap();
    assert!(files.start(own).is_err());
}

// Every platform's daily maintenance drops the downloads nobody opened for as
// long as the setting says, 30 days unless the person chose.
#[test]
fn cleanup_follows_the_persons_setting() {
    let folder = Folder::new();
    let files = folder.files();
    assert_eq!(files.clean().unwrap(), 0);
    files.start(folder.0.join("own")).unwrap();
    let materials = folder.0.join("own/material/2026-3Q/CSC.T251/materials");
    fs::create_dir_all(&materials).unwrap();
    let opened = |name: &str, days: u64| {
        let path = materials.join(name);
        fs::write(&path, "slides").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60))
            .unwrap();
        path
    };
    let old = opened("old-0123abcd.pdf", 31);
    let recent = opened("recent-0123abcd.pdf", 10);
    assert_eq!(files.clean().unwrap(), 1);
    assert!(!old.exists() && recent.exists());
    files
        .store
        .put_workspace_setting("devicePreferences", serde_json::json!({"autoCleanDays": 7}))
        .unwrap();
    assert_eq!(files.clean().unwrap(), 1);
    assert!(!recent.exists());
}
