use super::*;
use crate::events::{SchoolDownloadEvent, SchoolDownloadState};
use app_jobs::{
    cloud::SyncState,
    events::IngestOutcome,
    public::updates,
    school::{IngestState, Scope},
    status::{
        Label, RetryPlan, SyncAttention, SyncAttentionProblem, SyncFailure, SyncSnapshot, SyncWork,
    },
};
use app_rules::school::site::SchoolSite;
use app_school::browser::{
    LoadFailure, SchoolWebAccess, SchoolWebAction, SchoolWebFailure, SchoolWebNotice,
    SchoolWebPage, SchoolWebProblem,
};

#[test]
fn workspace_events_preserve_desktop_names_and_payloads() {
    for (source, expected) in [
        (WorkspaceChangeSource::UserIntent, "user-intent"),
        (WorkspaceChangeSource::ReferencePull, "reference-pull"),
        (WorkspaceChangeSource::SchoolPull, "school-pull"),
        (WorkspaceChangeSource::Scheduler, "scheduler"),
        (WorkspaceChangeSource::Mcp, "mcp"),
        (WorkspaceChangeSource::CloudSync, "cloud-sync"),
        (WorkspaceChangeSource::CloudRestore, "cloud-restore"),
        (WorkspaceChangeSource::Reset, "reset"),
    ] {
        let event = CoreEvent::WorkspaceChanged {
            source,
            changes: vec![WorkspaceChange::Courses, WorkspaceChange::ScheduledTasks],
            seq: 7,
        };
        assert_eq!(event.name(), "workspace-changed");
        assert_eq!(
            event.payload(),
            json!({ "source": expected, "changes": ["courses", "scheduled-tasks"], "seq": 7 })
        );
    }
}

#[test]
fn shell_event_names_and_payloads_follow_the_wire_contract() {
    let url = "https://lms.s.isct.ac.jp/course/view.php?id=1".to_string();
    let retry_at = chrono::DateTime::parse_from_rfc3339("2026-11-20T04:30:00Z")
        .unwrap()
        .to_utc();
    let cases = [
        (
            CoreEvent::OcrProgress {
                operation_id: 42,
                completed: 7,
                total: 70,
            },
            "ocr-progress",
            json!({"/operationId": 42, "/completed": 7, "/total": 70}),
        ),
        (
            CoreEvent::SchoolWebPage(SchoolWebPage {
                site: SchoolSite::ScienceLms,
                revision: 9,
                url: Some(url.clone()),
                popups: 2,
                back: true,
                forward: false,
                notice: Some(SchoolWebFailure {
                    url: Some(url.clone()),
                    reason: LoadFailure::HostNotFound,
                }),
                access: Some(SchoolWebAccess::Problem {
                    problem: SchoolWebProblem::Rejected,
                    title: "web.signIn.rejected".into(),
                    time: None,
                    action: Some(SchoolWebAction::UpdatePassword),
                }),
                sign_in: true,
                by_hand: false,
                account: None,
                otp: None,
                styles: Some(true),
            }),
            "school-web-page",
            json!({
                "/site": "science-lms",
                "/revision": 9,
                "/popups": 2,
                "/back": true,
                "/forward": false,
                "/notice/reason": "host-not-found",
                "/notice/url": url,
                "/access/problem": "rejected",
                "/access/title": "web.signIn.rejected",
                "/access/action": "update-password",
                "/signIn": true,
                "/styles": true,
            }),
        ),
        (
            CoreEvent::SchoolWebNotice {
                site: SchoolSite::Kyomu,
                notice: SchoolWebNotice::Reopened { url: url.clone() },
            },
            "school-web-notice",
            json!({"/site": "kyomu", "/kind": "reopened", "/url": url}),
        ),
        (
            CoreEvent::SchoolIngest(IngestOutcome {
                site: SchoolSite::Kyomu,
                kind: "grades".into(),
                state: IngestState::Unavailable,
                changed: 0,
                message: "Not offered".into(),
            }),
            "school-ingest",
            json!({
                "/site": "kyomu",
                "/kind": "grades",
                "/state": "unavailable",
                "/message": "Not offered",
            }),
        ),
        (
            CoreEvent::SchoolDownload(SchoolDownloadEvent {
                site: SchoolSite::ScienceLms,
                state: SchoolDownloadState::Done,
                name: "notes.pdf".into(),
                path: Some("/Downloads/notes.pdf".into()),
            }),
            "school-download",
            json!({
                "/site": "science-lms",
                "/state": "done",
                "/name": "notes.pdf",
                "/path": "/Downloads/notes.pdf",
            }),
        ),
        (
            CoreEvent::SyncSnapshot(SyncSnapshot {
                generation: 2,
                attention: SyncAttention {
                    primary: Some(SyncWork::Problem),
                    problem: Some(SyncAttentionProblem::RunFailed {
                        dataset: "lms.course".into(),
                        failure: SyncFailure {
                            kind: "http-503".into(),
                            reason: Label {
                                key: "syncStatus.failure.serverFailed".into(),
                                args: [("status".into(), Some("503".into()))].into(),
                            },
                            keys_failed: 1,
                            retry_at: Some(retry_at),
                            explanation: None,
                            detail: None,
                        },
                        retry: Some(RetryPlan {
                            scopes: vec![Scope::Course { lms_course_id: 42 }],
                        }),
                    }),
                    busy: false,
                },
                ..SyncSnapshot::default()
            }),
            "sync-snapshot",
            json!({
                "/attention/primary/kind": "problem",
                "/attention/problem/kind": "run-failed",
                "/attention/problem/dataset": "lms.course",
                "/attention/problem/failure/keysFailed": 1,
                "/attention/problem/failure/reason/args/status": "503",
                "/attention/problem/retry/scopes/0/lmsCourseId": 42,
            }),
        ),
        (
            CoreEvent::CloudSyncState(SyncState::default()),
            "cloud-sync-state",
            json!({"/syncing": false, "/localVersion": "", "/providers": []}),
        ),
        (
            CoreEvent::WakeDirective(app_jobs::engine::WakeDirective {
                revision: 5,
                at: Some(retry_at),
                background: vec![],
            }),
            "wake-directive",
            json!({"/revision": 5, "/at": "2026-11-20T04:30:00Z", "/background": []}),
        ),
        (
            CoreEvent::ExamAccount(crate::exam_share::ExamAccount {
                status: crate::exam_share::ExamAccountStatus::Connected,
                email: Some("student@m.isct.ac.jp".into()),
                upload: crate::exam_share::ExamUploadStatus {
                    phase: crate::exam_share::ExamUploadPhase::Transferring,
                    sent: 4,
                    total: 9,
                    cancellable: true,
                },
            }),
            "exam-account",
            json!({
                "/status": "connected",
                "/email": "student@m.isct.ac.jp",
                "/upload/phase": "transferring",
                "/upload/sent": 4,
                "/upload/total": 9,
                "/upload/cancellable": true,
            }),
        ),
        (
            CoreEvent::AppUpdate(updates::AppUpdate {
                up_to_date: false,
                check_failed: false,
                release: Some(updates::AppRelease {
                    version: "1.3.2".into(),
                    url: "https://apps.apple.com/jp/app/id1".into(),
                    notes: vec!["Faster sync.".into()],
                }),
                prompt: true,
            }),
            "app-update",
            json!({
                "/upToDate": false,
                "/release/version": "1.3.2",
                "/release/url": "https://apps.apple.com/jp/app/id1",
                "/release/notes/0": "Faster sync.",
                "/prompt": true,
            }),
        ),
    ];
    for (event, name, fields) in cases {
        assert_eq!(event.name(), name);
        let payload = event.payload();
        for (path, expected) in fields.as_object().unwrap() {
            assert_eq!(payload.pointer(path), Some(expected), "{name}{path}");
        }
    }
}
