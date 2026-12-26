use super::*;
use std::collections::BTreeSet;

/// Where a command of the desktop's IPC or a method of the phone SDK stands.
enum Place {
    /// This operation, or every operation of this domain.
    Is(&'static str),
    /// An operation not in the list yet, under the name it will have.
    Planned(&'static str),
    /// No operation: it presents, or tells Core a fact about the running app.
    Shell(&'static str),
    /// Moves a view or feeds a camera: for the development command line.
    Debug(&'static str),
    /// Carries a secret: never offered outside the app.
    Secret,
}
use Place::{Debug, Is, Planned, Secret, Shell};

type Names = &'static [&'static str];

/// Every entry to Core: where it stands, the desktop's commands (a plugin's
/// under its name) and the phone SDK's `Session` methods and functions.
#[rustfmt::skip]
const ENTRIES: &[(Place, Names, Names)] = &[
    (Is("query"), &["schedule_query"], &["schedule_query"]),
    (Is("commit"), &["commit"], &["commit"]),
    (Is("courses.search"), &["finder_query"], &["finder_query"]),
    (Is("courses.required"), &["required_courses"], &[]),
    (Is("courses.year-plan"), &["year_plan"], &[]),
    (Is("courses.year-choices"), &["year_choices"], &[]),
    (Is("backup.export"), &["export_backup"], &["export_backup"]),
    (Is("sync.status"), &["sync_snapshot"], &["sync_snapshot"]),
    (Is("reset-preview"), &["reset_preview"], &["reset_preview"]),

    (Planned("backup.import"), &["import_backup"], &["import_backup"]),
    (Planned("backup.run-scheduled"), &["run_scheduled_task"], &[]),
    (Planned("reset"), &["reset"], &["reset"]),
    (Planned("sync.refresh"), &["sync_hint"], &["sync_hint"]),
    (Is("accounts.status"), &["school_credential_status", "school_session_snapshot"], &["credential_status", "school_session"]),
    (Is("accounts.connect"), &["connect_school", "import_school_otp", "parse_school_matrix"], &["connect_school", "import_otp", "parse_matrix_text"]),
    (Planned("accounts.retry"), &["retry_school"], &["retry_school"]),
    (Is("accounts.delete"), &["delete_credentials"], &["delete_credentials"]),
    (Planned("cloud.status"), &["cloud_state"], &["cloud_state"]),
    (Planned("cloud.set-enabled"), &["set_cloud_enabled"], &["set_cloud_enabled"]),
    (Planned("cloud.set-automatic"), &["set_cloud_automatic"], &["set_cloud_automatic"]),
    (Planned("cloud.sync"), &["sync_cloud"], &["sync_cloud"]),
    (Planned("cloud.preview-restore"), &["preview_cloud_restore"], &["preview_cloud_restore"]),
    (Planned("cloud.restore"), &["restore_cloud"], &["restore_cloud"]),
    (Planned("credential-backup.status"), &["credential_backup_state"], &["credential_backup_state"]),
    (Planned("credential-backup.enable"), &["enable_credential_backup"], &["enable_credential_backup"]),
    (Planned("credential-backup.change-password"), &["change_credential_backup_password"], &["change_credential_backup_password"]),
    (Planned("credential-backup.disable"), &["disable_credential_backup"], &["disable_credential_backup"]),
    (Planned("credential-backup.delete"), &["delete_credential_backup"], &["delete_credential_backup"]),
    // `load_picture` is the same for a picture in the text, within the
    // automatic download limit.
    (Is("materials.open"), &["open_material"], &["open_material", "load_picture"]),
    (Is("materials.folder"), &["course_storage_info"], &[]),
    (Planned("materials.choose-folder"), &["choose_course_storage"], &[]),
    (Is("notes.save"), &["save_course_note"], &[]),
    (Is("notes.read"), &["read_course_note"], &[]),
    (Is("notes.move"), &["move_course_note"], &[]),
    (Is("notes.list"), &["list_course_notes"], &[]),
    (Planned("workspaces.show"), &["assignment_workspace"], &[]),
    (Planned("workspaces.create"), &["create_assignment_workspace"], &[]),
    (Planned("workspaces.add-files"), &["hand_in_limits", "pick_hand_in_files", "drop_hand_in_files"], &[]),
    (Planned("workspaces.set-submission"), &["set_workspace_submission"], &[]),
    // From the assignment's folder on the desktop, from shared files on a phone.
    (Planned("workspaces.prepare"), &["prepare_workspace_submission"], &[]),
    (Planned("hand-in.prepare"), &[], &["prepare_hand_in"]),
    (Planned("workspaces.delete"), &["delete_workspace"], &[]),
    (Planned("workspaces.clean"), &["clean_workspaces"], &[]),
    (Planned("past-exams"), &["exam_share", "exam_retain_file"], &["exam_share"]),
    (Planned("updates.check"), &["check_app_update", "app_update_state"], &["check_app_update", "app_update"]),
    (Planned("updates.set-aside"), &["set_app_update_aside"], &["set_app_update_aside"]),
    (Planned("logs.export"), &["export_application_logs", "watch_application_logs"], &["export_application_logs"]),
    (Planned("school-pages.set-styles"), &["set_school_page_styles"], &["set_school_page_styles"]),
    (Is("campus-printer.status"), &["campus-printer.status"], &[]),
    (Planned("campus-printer.install"), &["campus-printer.install"], &[]),
    (Planned("campus-printer.print"), &[], &["campus_print", "campus_printer_capabilities", "campus_printer_state", "campus_print_is_pdf", "campus_print_image_layout", "campus_print_selection", "campus_print_progress", "acknowledge_campus_print"]),
    (Planned("campus-vpn"), &["campus-vpn.status", "campus-vpn.connect", "campus-vpn.disconnect", "campus-vpn.on_demand", "campus-vpn.publishers", "campus-vpn.install"], &[]),
    (Planned("campus-wifi"), &["campus-wifi.status", "campus-wifi.connect"], &["campus_wifi_on_interface", "campus_wifi_sign_in"]),
    (Planned("campus-map"), &[], &["campus_map_has", "campus_map_open", "campus_map_search", "campus_map_send", "campus_map_upload_photo", "campus_map_close"]),
    (Planned("watch"), &[], &["subscribe", "read_version"]),

    (Secret, &["read_saved_secret", "copy_saved_secret", "copy_shown_secret", "copy_otp_draft", "agent_connection", "school_otp_code"], &["read_saved_secret", "school_otp_code", "copied_secret_seconds"]),

    (Debug("reads a photo or the camera"), &["recognize_matrix_image", "begin_matrix_camera", "track_matrix_camera_frame", "capture_matrix_keyframe", "process_matrix_camera", "stop_matrix_camera"], &["begin_matrix_camera", "prepare_scanner", "scan_matrix"]),
    (Debug("drives a school page's view"), &["open_school_site", "school_web_page", "set_school_web_bounds", "hide_school_web", "leave_school_web", "reload_school_web", "cancel_school_web_sign_in", "navigate_school_web", "school_web_back", "school_web_forward", "close_school_web_popup", "set_school_web_zoom", "configure_school_web_policy", "set_kyomu_guide", "school_otp_intent", "resolve_school_url"], &["open_school", "school_web_page", "leave_school", "reload_school", "cancel_school_sign_in", "back_school", "forward_school", "school_otp_intent"]),

    (Shell("the app's own life: windows, timers and the system's wake-ups"), &["widget_frontend_ready", "prepare_finder", "install_app_update", "download_app_update"], &["open", "shutdown", "suspend", "resume", "wake_directive", "deadline_reached", "begin_background_opportunity", "end_background_opportunity", "wake_delay_ms", "clock_offset_ms", "start_app_updates"]),
    (Shell("hands Core a port of the platform"), &[], &["attach_reminder_port", "refresh_reminder_port", "attach_owner_check", "attach_widgets", "refresh_widgets", "widget_route", "vault_item", "cloudkit_record", "read_cookie_info", "identity_pages"]),
    (Shell("opens, shares or copies with the system"), &["open_external", "open_feedback_form", "open_project_link", "copy_application_logs", "open_workspace", "open_course_file", "copy_course_file", "share_course_file", "reveal_download", "exam_open_file", "exam_save_copy", "save_file", "exam_upload_pick_files", "exam_upload_clear_files"], &["save_school_file", "cancel_hand_in", "feedback_form_url", "project_link_url"]),
    (Shell("asks for or shows a notification"), &["request_notification_permission", "notification_permission", "open_notification_settings", "notify"], &[]),
    (Shell("what the planner's Undo and Redo would act on, for this session"), &["plan_history"], &[]),
    (Shell("sets up other programs on this computer to reach the app"), &["agent_clients", "install_agent_client", "remove_agent_client"], &[]),
    (Shell("cuts an answer's text for the platform's text view"), &[], &["lms_blocks"]),
    (Shell("describes the app or the device to its pages"), &["runtime_capabilities", "device_description", "application_error"], &["capabilities", "error_copy_key", "campus_wifi_copy_key", "school_site_name", "school_start_url", "is_school_domain", "attachment_shown_in_place", "decode_school_web_page", "decode_sync_snapshot", "decode_school_session"]),
];

fn source(path: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    std::fs::read_to_string(format!("{root}{path}")).unwrap()
}

fn captures(pattern: &str, text: &str) -> Vec<String> {
    regex::Regex::new(pattern)
        .unwrap()
        .captures_iter(text)
        .map(|found| found[1].to_owned())
        .collect()
}

/// The commands one `generate_handler!` registers.
fn handlers(path: &str) -> Vec<String> {
    let text = source(path);
    let start = text.find("generate_handler![").unwrap() + "generate_handler![".len();
    let body = regex::Regex::new(r"#\[[^\]]*\]").unwrap();
    let body = body.replace_all(&text[start..], "");
    captures(r"(\w+)\s*(?:,|$)", body[..body.find(']').unwrap()].trim_end())
}

fn desktop() -> BTreeSet<String> {
    let src = "apps/desktop/src-tauri/src";
    let mut found: BTreeSet<String> = handlers(&format!("{src}/lib.rs")).into_iter().collect();
    for (plugin, file) in [
        ("campus-printer", "campus_printer/mod.rs"),
        ("campus-vpn", "campus_vpn/mod.rs"),
        ("campus-wifi", "campus_wifi/mod.rs"),
    ] {
        found.extend(
            handlers(&format!("{src}/plugins/{file}"))
                .iter()
                .map(|command| format!("{plugin}.{command}")),
        );
    }
    found
}

fn phones() -> BTreeSet<String> {
    let export = r"#\[uniffi::export[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*";
    let mut text = String::new();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../app-ffi/src");
    let ports = concat!(env!("CARGO_MANIFEST_DIR"), "/../app-ffi/src/ports");
    let files = [root, ports].map(|folder| std::fs::read_dir(folder).unwrap());
    for file in files.into_iter().flatten() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|kind| kind == "rs") {
            text += &std::fs::read_to_string(path).unwrap();
        }
    }
    let functions = captures(&format!(r"{export}pub (?:async )?fn (\w+)"), &text);
    let session = format!(r"{export}impl Session \{{(?s:(.*?))\n\}}");
    let methods = captures(r"\n    pub (?:async )?fn (\w+)", &captures(&session, &text).concat());
    functions.into_iter().chain(methods).collect()
}

// A command or SDK method nobody placed is how the entries came to offer the
// same thing under two names, or a rule of its own to one of them.
#[test]
fn every_entry_to_core_is_an_operation_or_says_why_not() {
    let placed = |side: fn(&(Place, Names, Names)) -> Names| {
        let all: Vec<&str> = ENTRIES.iter().flat_map(side).copied().collect();
        let once: BTreeSet<String> = all.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(all.len(), once.len(), "an entry is placed twice");
        once
    };
    assert_eq!(placed(|entry| entry.1), desktop());
    assert_eq!(placed(|entry| entry.2), phones());

    let operations = operations();
    // Undo receipts live only in the process that made the change.
    for operation in &operations {
        assert!(!operation.name().starts_with("commit.undo-"), "{}", operation.name());
        assert!(!operation.about.is_empty(), "{} says nothing", operation.name());
    }
    for (place, desktop, phones) in ENTRIES {
        if let (Is(name) | Planned(name), [desktop], [phone]) = (place, *desktop, *phones) {
            assert_eq!(desktop, phone, "{name} has two names");
        }
        let matches = |name: &str| {
            operations
                .iter()
                .any(|operation| operation.domain == name || operation.name() == name)
        };
        match place {
            Is(name) => assert!(matches(name), "{name} is not an operation"),
            Planned(name) => assert!(!matches(name), "{name} is an operation now"),
            Shell(why) | Debug(why) => assert!(!why.is_empty()),
            Secret => {}
        }
    }
}

/// Answers the questions in order, and keeps what was asked.
struct Typist(std::sync::Mutex<(Vec<&'static str>, Vec<Question>)>);

impl Typist {
    fn new(answers: &[&'static str]) -> Self {
        Self(std::sync::Mutex::new((answers.to_vec(), Vec::new())))
    }

    fn asked(&self) -> Vec<Question> {
        self.0.lock().unwrap().1.clone()
    }
}

impl Person for Typist {
    fn ask(&self, question: Question) -> Result<String, CoreFailure> {
        let mut state = self.0.lock().unwrap();
        state.1.push(question);
        Ok(state.0.remove(0).into())
    }
    fn confirm(&self, _: &str) -> Result<bool, CoreFailure> {
        panic!("a sign-in runs without a confirmation")
    }
}

// What is typed reaches the sign-in whole, and a paste of the card is read to
// its last row even when a row is wrong: the rest would reach the shell.
#[test]
fn a_sign_in_asks_for_its_secrets_and_takes_the_matrix_row_by_row() {
    let science = Typist::new(&["password", "JBSW Y3DP EHPK 3PXP"]);
    let typed_in = typed(&science, SchoolAuthProfile::Science, Some("person".to_owned())).unwrap();
    assert_eq!(typed_in.username, "person");
    assert_eq!(typed_in.password, "password");
    assert_eq!(typed_in.otp_secret, "JBSWY3DPEHPK3PXP");
    assert!(science.asked().into_iter().all(Question::hidden));

    let rows = [
        "ABCDEFGHIJ",
        "BCDEFGHIJK",
        "C D E F G H I J K L",
        "DEFGHIJKLM",
        "EFGHIJKLMN",
        "FGHIJKLMNO",
        "GHIJKLMNOP",
    ];
    let card =
        |rows: [&'static str; 7]| Typist::new(&[&["25B00000", "password"][..], &rows].concat());
    let tokyo_tech = card(rows);
    let typed_in = typed(&tokyo_tech, SchoolAuthProfile::TokyoTech, None).unwrap();
    assert_eq!(typed_in.matrix, rows.concat().replace(' ', ""));

    let mut short = rows;
    short[0] = "ABC";
    let tokyo_tech = card(short);
    assert!(typed(&tokyo_tech, SchoolAuthProfile::TokyoTech, None).is_err());
    assert_eq!(tokyo_tech.asked().last(), Some(&Question::MatrixRow(MATRIX_ROWS)));
}

// A sign-in the school did not accept saves nothing and hands nothing back.
#[cfg(not(feature = "demo"))]
#[tokio::test]
async fn a_connect_without_an_answer_saves_nothing_and_shows_no_secret() {
    use crate::test_support;
    use app_school::session::auth::SchoolAuthService;
    let vault = test_support::MemoryVault::default();
    let core = Core::new(
        test_support::data("connect"),
        std::sync::Arc::new(SchoolAuthService::new(vault.clone())),
    );
    // Offline from the start: nothing typed here may leave for the school.
    core.sessions()
        .network(app_school::session::Network::Offline);
    let connect = operations()
        .into_iter()
        .find(|operation| operation.name() == "accounts.connect")
        .unwrap();
    let person = Typist::new(&["person", "a-password", "JBSWY3DPEHPK3PXP"]);
    let outcome = connect.call(&core, &person, Map::new()).await.unwrap();
    assert_eq!(outcome["kind"], "unreachable");
    let outcome = outcome.to_string();
    assert!(!outcome.contains("a-password") && !outcome.contains("JBSW"));
    assert!(vault.0.lock().unwrap().is_empty());
}
