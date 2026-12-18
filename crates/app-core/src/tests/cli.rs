use super::*;
use app_core::operations::Level;

struct Data(PathBuf);

impl Data {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("isctcomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    async fn run(&self, words: &[&str]) -> Result<Value, CoreFailure> {
        let operations = operations();
        let folder = self.0.to_str().unwrap();
        let line = ["isctcomp"].into_iter().chain(words.iter().copied());
        let matches = command(&operations)
            .try_get_matches_from(line.chain(["--data", folder]))
            .unwrap();
        run(&operations, &matches)
            .await
            .map(|answer| serde_json::from_str(&answer).unwrap())
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// What one run commits the next reads, with Core alone: no shell attached a
// port, and the folder is free again when a run ends.
#[tokio::test]
async fn a_change_and_the_queries_after_it_need_no_shell() {
    let data = Data::new();
    let commit = data
        .run(&[
            "commit",
            "set-study-profile",
            "--admission-year",
            "2024",
            "--study-enrollments",
            "[]",
        ])
        .await
        .unwrap();
    assert!(commit["seq"].is_number());
    let records = data
        .run(&["query", "records", "--fields", r#"["academicProfile"]"#])
        .await
        .unwrap();
    assert!(records["values"][0].to_string().contains("2024"));
    // `now` is Core's own clock unless given; a flag wins over `--json`.
    data.run(&["query", "today"]).await.unwrap();
    let page = data
        .run(&[
            "courses",
            "search",
            "--json",
            r#"{"year":2025,"term":"2026-3Q"}"#,
            "--year",
            "2026",
        ])
        .await
        .unwrap();
    assert_eq!(page["total"], 0);
}

// A failure carries the code a shell gets, an argument no operation takes is
// refused instead of ignored, and a wrong path makes no folder.
#[tokio::test]
async fn failures_carry_cores_codes_and_create_nothing() {
    let data = Data::new();
    let unknown = data
        .run(&["query", "today", "--json", r#"{"nwo":"2026-12-18"}"#])
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::InvalidInput);

    let open = DataStore::initialize_dir(data.0.clone()).unwrap();
    let busy = data.run(&["query", "preferences"]).await.unwrap_err();
    assert_eq!(busy.code, ErrorCode::DataFolderInUse);
    drop(open);

    let missing = Data(data.0.join("missing"));
    let refused = missing
        .run(&["commit", "add-term", "--term-id", "2026-3Q"])
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert!(!missing.0.exists());
}

// Every page opens on these before anything is synced.
#[tokio::test]
async fn every_read_that_needs_no_argument_answers_on_a_new_folder() {
    let data = Data::new();
    let all = operations();
    let reads = all
        .iter()
        .filter(|operation| operation.level == Level::Read && operation.required.is_empty());
    for operation in reads {
        let answer = data.run(&[operation.domain, &operation.action]).await;
        assert!(answer.is_ok(), "{}: {:?}", operation.name(), answer);
    }
}

#[test]
fn every_operation_makes_a_valid_command() {
    command(&operations()).debug_assert();
}
