use super::*;
use app_core::operations::Level;
use app_infra::vault::{test_support::MemoryVault, SecretVault};

const PASSWORD: &str = "hunter2-password";
const OTP: &str = "JBSWY3DPEHPK3PXP";

/// With both accounts saved, as a sign-in writes them.
fn saved_vault() -> MemoryVault {
    let vault = MemoryVault::default();
    let accounts = serde_json::json!({"version": 1, "accounts": {
        "science": {"username": "person", "password": PASSWORD, "otpSecret": OTP},
        "tokyo-tech": {"username": "25B00000", "password": PASSWORD, "matrix": "Q".repeat(70)},
    }});
    vault
        .store("school-accounts", &accounts.to_string())
        .unwrap();
    vault
}

/// Types the same text at every question, and agrees or not.
struct Types {
    text: &'static str,
    agrees: bool,
}

impl Person for Types {
    fn ask(&self, _: Question) -> Result<String, CoreFailure> {
        Ok(self.text.into())
    }
    fn confirm(&self, _: &str) -> Result<bool, CoreFailure> {
        Ok(self.agrees)
    }
}

struct Data(PathBuf);

impl Data {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("isctcomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    async fn run(&self, words: &[&str]) -> Result<Value, CoreFailure> {
        let nobody = Types {
            text: "",
            agrees: false,
        };
        self.run_as(words, Login::Own, MemoryVault::default(), nobody)
            .await
    }

    async fn agreed(&self, words: &[&str]) -> Result<Value, CoreFailure> {
        let person = Types {
            text: "",
            agrees: true,
        };
        self.run_as(words, Login::Own, MemoryVault::default(), person)
            .await
    }

    async fn run_as(
        &self,
        words: &[&str],
        login: Login,
        vault: MemoryVault,
        person: Types,
    ) -> Result<Value, CoreFailure> {
        let operations = operations();
        let folder = self.0.to_str().unwrap();
        let line = ["isctcomp"].into_iter().chain(words.iter().copied());
        let matches = command(&operations)
            .try_get_matches_from(line.chain(["--data", folder]))
            .unwrap();
        let accounts =
            SchoolAuthService::with_status_cache(vault, self.0.join("accounts").join(STATUS_FILE));
        run(&operations, &matches, login, accounts, &person)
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
            "--json",
            r#"{"admissionYear":2025}"#,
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
    assert_eq!(
        records["values"][0]["value"]["academicProfile"]["admissionYear"],
        2024
    );
}

// A backup file brings back what was changed since, clearing the school's
// caches leaves it, and neither starts without the person's yes.
#[tokio::test]
async fn a_backup_comes_back_and_outlives_the_school_caches() {
    let data = Data::new();
    let year = async |year: &str| {
        let words = ["commit", "set-study-profile", "--admission-year", year];
        data.run(&[&words[..], &["--study-enrollments", "[]"]].concat())
            .await
            .unwrap();
    };
    let saved = async || {
        let records = data
            .run(&["query", "records", "--fields", r#"["academicProfile"]"#])
            .await
            .unwrap();
        records["values"][0]["value"]["academicProfile"]["admissionYear"].clone()
    };
    year("2024").await;
    let backup = data.run(&["backup", "export"]).await.unwrap();
    let file = data.0.join("backup.json");
    std::fs::write(&file, backup.to_string()).unwrap();
    year("2025").await;

    let import = ["backup", "import", "--file", file.to_str().unwrap()];
    let refused = data.run(&import).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Cancelled);
    assert_eq!(saved().await, 2025);
    data.agreed(&import).await.unwrap();
    assert_eq!(saved().await, 2024);
    data.agreed(&["reset", "school-caches"]).await.unwrap();
    assert_eq!(saved().await, 2024);
}

// An edited export brings only its edits: what the app did since stays, a
// preview writes nothing, and an edit of what changed since is refused whole.
#[tokio::test]
async fn an_edited_export_keeps_what_the_app_did_since() {
    let data = Data::new();
    let add = async |title: &str| {
        let draft = serde_json::json!({"title": title, "room": "W1", "days": [1],
            "startTime": "10:00", "endTime": "11:00"});
        let words = ["commit", "save-event", "--term-id", "2026-3Q", "--draft"];
        data.run(&[&words[..], &[&draft.to_string()]].concat())
            .await
            .unwrap();
    };
    let events = async || {
        let backup = data.run(&["backup", "export"]).await.unwrap();
        let mut events: Vec<_> = backup["tables"]["personal_events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["deletedAt"].is_null())
            .map(|event| {
                let shown = |field: &str| event[field].as_str().unwrap().to_owned();
                (shown("title"), shown("room"))
            })
            .collect();
        events.sort();
        events
    };
    let event = |title: &str, room: &str| (title.to_owned(), room.to_owned());
    add("Club").await;
    add("Dropped").await;
    let export = data.run(&["backup", "export"]).await.unwrap();
    let original = data.0.join("original.json");
    std::fs::write(&original, export.to_string()).unwrap();
    let edited = |name: &str, edit: fn(&mut Vec<Value>)| {
        let mut copy = export.clone();
        edit(copy["tables"]["personal_events"].as_array_mut().unwrap());
        let file = data.0.join(name);
        std::fs::write(&file, copy.to_string()).unwrap();
        file.to_str().unwrap().to_owned()
    };
    fn club(events: &mut [Value]) -> &mut Value {
        events
            .iter_mut()
            .find(|row| row["title"] == "Club")
            .unwrap()
    }
    let original = original.to_str().unwrap();
    let room = edited("room.json", |events| club(events)["room"] = "W2".into());
    let apply = ["backup", "apply", "--original", original, "--file"];
    data.agreed(&[&apply[..], &[&room]].concat()).await.unwrap();
    add("Since").await;
    let since = [
        event("Club", "W2"),
        event("Dropped", "W1"),
        event("Since", "W1"),
    ];
    assert_eq!(events().await, since);

    let title = edited("title.json", |events| {
        club(events)["title"] = "Circle".into();
        events.retain(|row| row["title"] != "Dropped");
    });
    let preview = ["backup", "preview", "--original", original, "--file"];
    let shown = data.run(&[&preview[..], &[&title]].concat()).await.unwrap();
    assert_eq!(shown["sections"].as_array().unwrap().len(), 2);
    let title = [&apply[..], &[&title]].concat();
    let refused = data.run(&title).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Cancelled);
    assert_eq!(events().await, since);
    data.agreed(&title).await.unwrap();
    let applied = [event("Circle", "W2"), event("Since", "W1")];
    assert_eq!(events().await, applied);

    // The start time alone would fit; the room was changed since.
    let late = edited("late.json", |events| {
        club(events)["room"] = "W3".into();
        club(events)["startTime"] = "09:00".into();
    });
    let late = [&apply[..], &[&late]].concat();
    let conflict = data.agreed(&late).await.unwrap_err();
    assert_eq!(conflict.code, ErrorCode::Conflict);
    assert_eq!(events().await, applied);
}

// A program at a shell cannot let AI agents in; other settings need no yes.
#[tokio::test]
async fn only_the_person_changes_what_agents_may_do() {
    let data = Data::new();
    let set = async |edited: &str| {
        data.run(&["commit", "update-settings", "--edited", edited])
            .await
    };
    let refused = set(r#"{"agentAccess":{"enabled":true,"lmsWrites":true}}"#)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Cancelled);
    set(r#"{"density":"compact"}"#).await.unwrap();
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

#[tokio::test]
async fn every_read_that_needs_no_argument_answers_on_a_new_folder() {
    let data = Data::new();
    let all = operations();
    assert!(all
        .iter()
        .any(|op| op.name() == "query.today" && op.required.is_empty()));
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

// The app's accounts are only for the build that ships with the app. Any
// other has a vault and a status of its own, or it would overwrite the app's.
#[test]
fn only_the_build_inside_the_app_uses_the_accounts_the_app_saved() {
    assert_ne!(Login::App.vault(), Login::Own.vault());
    assert_ne!(Login::App.status_folder(), Login::Own.status_folder());

    // Where the installed app keeps them.
    let app: Value = serde_json::from_str(include_str!(
        "../../../../apps/desktop/src-tauri/tauri.conf.json"
    ))
    .unwrap();
    assert_eq!(app["productName"], APP_SERVICE);
    assert_eq!(app["identifier"], Login::App.status_folder());
}

// What a run writes is its answer or its failure; nothing the vault holds or
// the person typed is in either.
#[tokio::test]
async fn no_secret_is_in_an_answer_or_a_failure() {
    let data = Data::new();
    let typed = |text| Types {
        text,
        agrees: false,
    };
    let run = |words: &'static [&'static str], text| {
        data.run_as(words, Login::Own, saved_vault(), typed(text))
    };

    let status = run(&["accounts", "status"], "").await.unwrap();
    assert_eq!(status["credentials"]["science"]["username"], "person");
    assert_eq!(status["credentials"]["tokyoTech"]["hasMatrix"], true);

    let mut shown = vec![status.to_string()];
    // Each is refused before anything is sent.
    for (words, text, code) in [
        (
            &["accounts", "connect"][..],
            "hunter2-password",
            ErrorCode::OtpImportInvalid,
        ),
        (
            &["accounts", "connect", "--profile", "tokyo-tech"],
            "hunter2-password",
            ErrorCode::InvalidInput,
        ),
        (
            &[
                "accounts",
                "connect",
                "--json",
                r#"{"password":"hunter2-password"}"#,
            ],
            "",
            ErrorCode::InvalidInput,
        ),
    ] {
        let failure = run(words, text).await.unwrap_err();
        assert_eq!(failure.code, code, "{words:?}: {failure}");
        shown.push(json(&failure).unwrap());
    }
    let operations = operations();
    let flag = command(&operations)
        .try_get_matches_from(["isctcomp", "accounts", "connect", "--password", PASSWORD])
        .unwrap_err();
    shown.push(flag.to_string());
    for text in shown {
        for secret in [PASSWORD, OTP, "QQQQ"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

// Deleting needs a yes every time. The app's web view stays signed in until
// the app clears it, so its account is kept, to be signed out there.
#[tokio::test]
async fn deleting_an_account_asks_and_leaves_the_apps_to_finish_in_the_app() {
    let data = Data::new();
    let words = ["accounts", "delete", "--profile", "science"];
    let delete = |login, vault: &MemoryVault, agrees| {
        data.run_as(&words, login, vault.clone(), Types { text: "", agrees })
    };
    let saved = |vault: &MemoryVault| {
        let accounts = vault.load("school-accounts").unwrap().unwrap();
        (
            accounts.contains("science"),
            accounts.contains("tokyo-tech"),
        )
    };
    let vault = saved_vault();

    let refused = delete(Login::Own, &vault, false).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Cancelled);
    let left = delete(Login::App, &vault, true).await.unwrap_err();
    assert_eq!(left.code, ErrorCode::SignOutIncomplete);
    assert_eq!(saved(&vault), (true, true));

    assert_eq!(delete(Login::Own, &vault, true).await.unwrap(), true);
    assert_eq!(saved(&vault), (false, true));
}
