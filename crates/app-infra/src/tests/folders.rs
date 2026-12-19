use std::{fs, path::PathBuf, sync::LazyLock, time::Duration};

/// A path for `name` that no other test has. Nothing is there yet.
///
/// A run's folders are together and the next run an hour later removes them:
/// a `tempfile::TempDir` would have to outlive every store opened inside it,
/// and tests that kept no guard left theirs behind for good.
pub fn folder(name: &str) -> PathBuf {
    static RUN: LazyLock<PathBuf> = LazyLock::new(|| {
        let runs = std::env::temp_dir().join("isct-core-tests");
        for run in fs::read_dir(&runs).into_iter().flatten().flatten() {
            let age = run.metadata().and_then(|entry| entry.modified()).ok();
            if age.and_then(|at| at.elapsed().ok()) > Some(Duration::from_secs(3600)) {
                let _ = fs::remove_dir_all(run.path());
            }
        }
        let run = runs.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&run).unwrap();
        run
    });
    RUN.join(format!("{name}-{}", uuid::Uuid::new_v4()))
}

/// `folder`, made.
pub fn made_folder(name: &str) -> PathBuf {
    let path = folder(name);
    fs::create_dir_all(&path).unwrap();
    path
}
