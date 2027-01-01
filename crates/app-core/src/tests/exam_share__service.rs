//! Uploads, opened files and the account over HTTP: which requests go out, in
//! which order, and what a refusal, a lost answer or a cancel leaves behind.
//! A stand-in answers them, since a test cannot publish files at the service.
use super::*;
use crate::test_support::{data, folder, MemoryVault};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::sync::Mutex as StdMutex;
use std::{collections::HashMap, path::Path};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

const TOKEN: &str = "POST /securetoken.googleapis.com/v1/token";
const PUT: &str = "PUT /bucket.r2.cloudflarestorage.com/exams/u1/key";
const GET_FILE: &str = "GET /bucket.r2.cloudflarestorage.com/exams/u1/key";
const FILE_URL: &str = "https://bucket.r2.cloudflarestorage.com/exams/u1/key?signed=1";

/// What the stand-in answers to one request; `None` leaves it waiting.
type Reply = Option<(u16, Vec<u8>)>;

#[derive(Default)]
struct Script {
    replies: StdMutex<HashMap<String, Reply>>,
    asked: StdMutex<Vec<String>>,
    bodies: StdMutex<HashMap<String, Vec<u8>>>,
    waiting: Notify,
}

impl Script {
    fn on(&self, request: &str, status: u16, body: Value) {
        self.reply(request, Some((status, body.to_string().into_bytes())));
    }

    fn reply(&self, request: &str, reply: Reply) {
        self.replies.lock().unwrap().insert(request.into(), reply);
    }

    /// The requests since the last call.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn sent(&self, request: &str) -> Value {
        serde_json::from_slice(&self.bodies.lock().unwrap()[request]).unwrap()
    }

    async fn serve(self: Arc<Self>, listener: TcpListener) {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let script = self.clone();
            tokio::spawn(async move { script.answer(stream).await });
        }
    }

    async fn answer(&self, mut stream: tokio::net::TcpStream) {
        let mut input = Vec::new();
        let head = loop {
            if let Some(end) = input.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end + 4;
            }
            if stream.read_buf(&mut input).await.unwrap_or(0) == 0 {
                return;
            }
        };
        let text = String::from_utf8_lossy(&input[..head]).to_ascii_lowercase();
        let length = text
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map_or(0, |length| length.trim().parse::<usize>().unwrap());
        while input.len() < head + length {
            if stream.read_buf(&mut input).await.unwrap_or(0) == 0 {
                return;
            }
        }
        let line = String::from_utf8_lossy(&input[..head]);
        let mut words = line.split(' ');
        let (method, target) = (words.next().unwrap(), words.next().unwrap());
        let path = target.split('?').next().unwrap();
        let path = path.strip_prefix("/sciencetokyoexam.com").unwrap_or(path);
        let request = format!("{method} {path}");
        self.asked.lock().unwrap().push(request.clone());
        self.bodies
            .lock()
            .unwrap()
            .insert(request.clone(), input[head..].to_vec());
        let reply = self.replies.lock().unwrap().get(&request).cloned();
        let Some((status, body)) = reply.unwrap_or(Some((404, b"{}".to_vec()))) else {
            self.waiting.notify_one();
            // Held until the client gives the request up.
            let _ = stream.read_buf(&mut input).await;
            return;
        };
        let head = format!(
            "HTTP/1.1 {status} Scripted\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&body).await;
    }
}

struct Scene {
    service: ExamShare,
    script: Arc<Script>,
    store: DataStore,
    vault: MemoryVault,
    folder: PathBuf,
    uploads: Arc<StdMutex<Vec<ExamUploadPhase>>>,
}

/// An account kept from an earlier run, whose service answers normally.
async fn scene(name: &str) -> Scene {
    let vault = MemoryVault::default();
    let kept =
        json!({"uid": "u1", "email": "a@m.isct.ac.jp", "refresh_token": "r1", "registered": true});
    vault.store(ACCOUNT, &kept.to_string()).unwrap();
    let folder = folder(&format!("exam-service-{name}"));
    std::fs::create_dir_all(&folder).unwrap();
    // Not a new installation, whose vault items iOS drops.
    std::fs::write(folder.join("installation"), []).unwrap();

    let uploads = Arc::new(StdMutex::new(Vec::new()));
    let seen = uploads.clone();
    let mut service = ExamShare::new(
        Arc::new(vault.clone()),
        folder.clone(),
        "1.5.0".into(),
        None,
        Arc::new(move |account: ExamAccount| {
            let mut seen = seen.lock().unwrap();
            if seen.last() != Some(&account.upload.phase) {
                seen.push(account.upload.phase);
            }
        }),
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    service.api.http = app_infra::http::client_builder()
        .no_proxy()
        .build()
        .unwrap();
    service.api.stand_in = Some(listener.local_addr().unwrap());

    let script = Arc::new(Script::default());
    script.on(
        "GET /api/client-config",
        200,
        json!({
            "minAppVersion": "1.4.0",
            "choices": {
                "uploadOccasions": ["final", "quiz"], "requestOccasions": ["final"],
                "numberedOccasions": ["quiz"], "roles": ["question", "answer"],
                "provenances": ["original"], "answerSources": ["unknown"],
                "wantedRoles": ["question"], "reportReasons": ["copyright"],
            },
            "limits": {"maxUploadBytes": 4096},
        }),
    );
    let claims = json!({
        "sub": "u1", "aud": client::FIREBASE_PROJECT,
        "iss": format!("https://securetoken.google.com/{}", client::FIREBASE_PROJECT),
        "exp": app_infra::clock::now().timestamp() + 3600,
    });
    let id_token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()));
    script.on(
        TOKEN,
        200,
        json!({"user_id": "u1", "refresh_token": "r2", "id_token": id_token}),
    );
    script.on("GET /api/me", 200, json!({"profile": {"role": "user"}}));
    script.on("POST /api/exams/hash-exists", 200, json!({"exists": false}));
    script.on(
        "POST /api/exams/uploads/authorize",
        200,
        json!({
            "storagePath": "exams/u1/key", "uploadUrl": FILE_URL,
            "contentType": "application/pdf",
        }),
    );
    script.reply(PUT, Some((200, Vec::new())));
    script.on("POST /api/exams", 200, json!({"examId": "e9"}));
    script.on("POST /api/exams/uploads/rollback", 200, json!({"deleted": true}));
    tokio::spawn(script.clone().serve(listener));
    Scene {
        service,
        script,
        store: data(&format!("exam-service-store-{name}")),
        vault,
        folder,
        uploads,
    }
}

impl Scene {
    async fn act(&self, action: ExamAction) -> Result<ExamAnswer, ExamError> {
        self.act_until(action, CancellationToken::new()).await
    }

    async fn act_until(
        &self,
        action: ExamAction,
        cancel: CancellationToken,
    ) -> Result<ExamAnswer, ExamError> {
        self.service.act(action, cancel, &self.store).await
    }

    async fn upload(&self) -> Result<ExamAnswer, ExamError> {
        self.act(self.an_upload()).await
    }

    fn an_upload(&self) -> ExamAction {
        let path = self.folder.join("paper.pdf");
        std::fs::write(&path, b"%PDF-1.7 paper").unwrap();
        let draft = json!({
            "subjectCodes": ["MTH.A202"], "teacherIds": [], "newTeachers": [], "allTeachers": false,
            "academicYear": 2025, "occasion": "final", "occasionText": "", "occasionNumber": 0,
            "variant": "", "role": "question", "roleText": "", "provenance": "original",
            "answerSource": null, "note": "", "requestId": null,
        });
        ExamAction::Upload {
            files: vec![ExamUploadFile {
                path: path.to_string_lossy().into(),
                name: "paper.pdf".into(),
            }],
            draft: serde_json::from_value(draft).unwrap(),
        }
    }

    /// Runs `action` and cancels it once `request` reached the service.
    async fn cancelled_at(
        &self,
        request: &str,
        action: ExamAction,
    ) -> Result<ExamAnswer, ExamError> {
        self.script.reply(request, None);
        let cancel = CancellationToken::new();
        let (answer, ()) = tokio::join!(self.act_until(action, cancel.clone()), async {
            self.script.waiting.notified().await;
            cancel.cancel();
        });
        answer
    }

    /// The step the journal would recover from, and whether it may start now.
    fn journal(&self) -> Option<(String, bool)> {
        let kept = std::fs::read(self.service.upload_journal("u1").0).ok()?;
        let kept: Value = serde_json::from_slice(&kept).unwrap();
        let ready = kept["retry_after"].as_i64().unwrap() <= app_infra::clock::now().timestamp();
        Some((kept["phase"].as_str().unwrap().into(), ready))
    }

    /// As if the wait before a recovery had passed.
    fn let_recovery_start(&self) {
        let path = self.service.upload_journal("u1").0;
        let mut kept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        kept["retry_after"] = 0.into();
        std::fs::write(&path, kept.to_string()).unwrap();
    }

    fn phases(&self) -> Vec<ExamUploadPhase> {
        std::mem::take(&mut *self.uploads.lock().unwrap())
    }
}

const RESUMED: [&str; 3] = ["GET /api/client-config", TOKEN, "GET /api/me"];
const PREPARED: [&str; 2] = [
    "POST /api/exams/hash-exists",
    "POST /api/exams/uploads/authorize",
];
const REGISTER: &str = "POST /api/exams";
const ROLLBACK: &str = "POST /api/exams/uploads/rollback";

fn requests(steps: &[&[&str]]) -> Vec<String> {
    steps
        .concat()
        .iter()
        .map(|step| (*step).to_owned())
        .collect()
}

fn uploaded(answer: Result<ExamAnswer, ExamError>) -> Option<String> {
    match answer {
        Ok(ExamAnswer::Uploaded(id)) => id,
        other => panic!("not uploaded: {other:?}"),
    }
}

/// The draft goes ahead of the file, the file ahead of the registration, and
/// the journal goes once the service has registered it.
#[tokio::test]
async fn an_upload_is_authorized_sent_and_registered() {
    use ExamUploadPhase::*;
    let scene = scene("upload").await;
    assert_eq!(uploaded(scene.upload().await).as_deref(), Some("e9"));
    assert_eq!(scene.script.asked(), requests(&[&RESUMED, &PREPARED, &[PUT, REGISTER]]));
    assert_eq!(scene.script.bodies.lock().unwrap()[PUT], b"%PDF-1.7 paper");
    let registered = scene.script.sent(REGISTER);
    assert_eq!(registered["storagePath"], "exams/u1/key");
    assert_eq!(registered["fileSize"], 14);
    assert_eq!(registered["occasion"], "final");
    assert_eq!(scene.journal(), None);
    assert_eq!(scene.phases(), [Preparing, Transferring, Registering, Idle]);

    // Known already: the service is not asked to take it.
    scene
        .script
        .on("POST /api/exams/hash-exists", 200, json!({"exists": true}));
    assert!(matches!(scene.upload().await, Err(ExamError::UploadDuplicate)));
    assert_eq!(scene.script.asked(), ["POST /api/exams/hash-exists"]);
    assert_eq!(scene.journal(), None);
}

/// A file that did not arrive is cleaned up by a recovery, not sent again.
#[tokio::test]
async fn a_failed_or_cancelled_transfer_waits_to_be_rolled_back() {
    let scene = scene("transfer").await;
    scene.script.on(PUT, 500, json!({}));
    assert!(matches!(scene.upload().await, Err(ExamError::Unavailable)));
    assert_eq!(scene.script.asked(), requests(&[&RESUMED, &PREPARED, &[PUT]]));
    assert_eq!(scene.journal(), Some(("Transfer".into(), false)));
    assert_eq!(scene.phases().last(), Some(&ExamUploadPhase::Pending));

    // Neither another upload nor an early recovery sends anything.
    assert!(matches!(scene.upload().await, Err(ExamError::UploadPending)));
    let recovered = scene.act(ExamAction::RecoverUpload).await;
    assert!(matches!(recovered, Err(ExamError::UploadPending)));
    assert!(scene.script.asked().is_empty());

    scene.let_recovery_start();
    let recovered = scene.act(ExamAction::RecoverUpload).await;
    assert!(matches!(recovered, Ok(ExamAnswer::Done)));
    assert_eq!(scene.script.asked(), [ROLLBACK]);
    assert_eq!(scene.script.sent(ROLLBACK), json!({"storagePath": "exams/u1/key"}));
    assert_eq!(scene.journal(), None);

    let cancelled = scene.cancelled_at(PUT, scene.an_upload()).await;
    assert!(matches!(cancelled, Err(ExamError::Cancelled)));
    assert_eq!(scene.script.asked(), requests(&[&PREPARED, &[PUT]]));
    assert_eq!(scene.journal(), Some(("Transfer".into(), false)));
}

/// A refusal removes the file at once; the refusal is what the person sees,
/// whatever the removal gives.
#[tokio::test]
async fn a_refused_registration_is_rolled_back() {
    let scene = scene("refused").await;
    scene
        .script
        .on(REGISTER, 403, json!({"code": "upload.quota_daily"}));
    assert!(matches!(scene.upload().await, Err(ExamError::UploadQuota)));
    let sent = requests(&[&RESUMED, &PREPARED, &[PUT, REGISTER, ROLLBACK]]);
    assert_eq!(scene.script.asked(), sent);
    assert_eq!(scene.journal(), None);

    scene.script.on(ROLLBACK, 200, json!({"deleted": false}));
    assert!(matches!(scene.upload().await, Err(ExamError::UploadQuota)));
    assert_eq!(scene.journal(), Some(("Cleanup".into(), true)));

    // The service uses the file after all: it was registered.
    scene
        .script
        .on(ROLLBACK, 409, json!({"code": "upload.rollback_in_use"}));
    let recovered = scene.act(ExamAction::RecoverUpload).await;
    assert!(matches!(recovered, Err(ExamError::UploadPending)));
    assert_eq!(scene.journal(), Some(("Register".into(), true)));
}

/// An answer that may have been lost is settled by registering again, which
/// the service answers as registered already.
#[tokio::test]
async fn a_registration_without_an_answer_is_settled_later() {
    let scene = scene("lost").await;
    scene.script.on(REGISTER, 500, json!({}));
    assert!(matches!(scene.upload().await, Err(ExamError::UploadPending)));
    assert_eq!(scene.journal(), Some(("Register".into(), false)));
    scene.script.asked();

    scene.let_recovery_start();
    scene
        .script
        .on(REGISTER, 409, json!({"code": "upload.already_registered"}));
    assert_eq!(uploaded(scene.act(ExamAction::RecoverUpload).await), None);
    assert_eq!(scene.script.asked(), [REGISTER]);
    assert_eq!(scene.journal(), None);
    assert!(matches!(scene.act(ExamAction::RecoverUpload).await, Ok(ExamAnswer::Done)));

    let cancelled = scene.cancelled_at(REGISTER, scene.an_upload()).await;
    assert!(matches!(cancelled, Err(ExamError::Cancelled)));
    assert_eq!(scene.journal(), Some(("Register".into(), false)));

    // The file is there either way, so an answer of any shape is a success.
    scene.let_recovery_start();
    scene.script.on(REGISTER, 200, json!({"examId": 9}));
    assert_eq!(uploaded(scene.act(ExamAction::RecoverUpload).await), None);
}

fn exam(updated_at: u64) -> Value {
    json!({"exam": {
        "id": "e1", "subjects": [], "teachers": [], "allTeachers": false, "academicYear": 2025,
        "occasion": "final", "occasionText": "", "occasionNumber": 0, "variant": "",
        "role": "question", "roleText": "", "note": null, "fileName": "a.pdf",
        "fileType": "application/pdf", "pairKey": null,
        "storagePath": "exams/u1/key", "updatedAt": updated_at,
    }})
}

const EXAM: &str = "GET /api/exams/e1";
const READ_URL: &str = "POST /api/files/read-url";
const SAVED: &str = "GET /api/me/saved-exams";
const VIEWED: &str = "POST /api/me/views/e1";

fn document(answer: Result<ExamAnswer, ExamError>) -> ExamLocalDocument {
    match answer {
        Ok(ExamAnswer::Document(document)) => document,
        other => panic!("not opened: {other:?}"),
    }
}

/// An opened file is kept, read again only when the service has a newer one,
/// and stands in while the service cannot be reached unless the person asked
/// to download it.
#[tokio::test]
async fn an_opened_file_is_kept_until_the_service_has_a_newer_one() {
    let scene = scene("open").await;
    let open = |download| scene.act(ExamAction::Open { id: "e1".into(), download });
    let files = || {
        let mut names: Vec<_> = std::fs::read_dir(scene.service.document_folder("u1", "e1"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "pdf"))
            .collect();
        names.sort();
        names
    };
    scene.script.on(EXAM, 200, exam(1));
    scene.script.on(READ_URL, 200, json!({"url": FILE_URL}));
    scene.script.reply(GET_FILE, Some((200, b"first".to_vec())));
    scene.script.on(SAVED, 200, json!({"examIds": ["e1"]}));
    scene.script.on(VIEWED, 200, json!({}));

    let first = document(open(false).await);
    assert_eq!((first.downloaded, first.saved, first.offline), (false, Some(true), false));
    assert_eq!(std::fs::read(&first.path).unwrap(), b"first");
    let steps = requests(&[&RESUMED, &[EXAM, READ_URL, GET_FILE, SAVED, VIEWED]]);
    assert_eq!(scene.script.asked(), steps);
    assert_eq!(scene.script.sent(READ_URL), json!({"storagePath": "exams/u1/key"}));

    // The same version: nothing is read again. What the service then cannot
    // say of it is left open.
    scene.script.on(SAVED, 500, json!({}));
    let again = document(open(true).await);
    assert_eq!((again.downloaded, again.saved), (true, None));
    assert_eq!(again.path, first.path);
    assert_eq!(scene.script.asked(), [EXAM, SAVED, VIEWED]);

    // A newer one replaces the file and stays downloaded.
    scene.script.on(EXAM, 200, exam(2));
    scene
        .script
        .reply(GET_FILE, Some((200, b"second".to_vec())));
    let newer = document(open(false).await);
    assert!(newer.downloaded && newer.path != first.path);
    assert_eq!(files(), [PathBuf::from(&newer.path)]);

    // Any step the service cannot take now leaves the kept file.
    scene.script.on(EXAM, 200, exam(3));
    for unreachable in [GET_FILE, READ_URL, EXAM] {
        scene.script.on(unreachable, 500, json!({}));
        scene.script.asked();
        let kept = document(open(false).await);
        assert_eq!((kept.offline, &kept.path), (true, &newer.path), "{unreachable}");
        assert_eq!(scene.script.asked().last().unwrap(), unreachable);
        assert!(matches!(open(true).await, Err(ExamError::Unavailable)), "{unreachable}");
        assert_eq!(files().len(), 1);
    }

    // An answer that says nothing of the exam does not say it is gone.
    scene.script.on(EXAM, 200, json!({"message": "busy"}));
    assert!(matches!(open(false).await, Err(ExamError::Response)));
    assert_eq!(files(), [PathBuf::from(&newer.path)]);

    // One the service no longer has goes here too.
    scene.script.on(EXAM, 200, json!({"exam": null}));
    assert!(matches!(open(false).await, Err(ExamError::NotFound)));
    assert!(!scene.service.document_folder("u1", "e1").exists());
}

/// A 404 of what the service asks around the file says nothing of the file:
/// the copy kept here stands in, as for any other failure of the service.
#[tokio::test]
async fn a_missing_endpoint_around_the_file_keeps_the_copy() {
    let mut scene = scene("endpoint").await;
    scene.script.on(EXAM, 200, exam(1));
    scene.script.on(READ_URL, 200, json!({"url": FILE_URL}));
    scene.script.on(SAVED, 200, json!({"examIds": []}));
    scene.script.reply(GET_FILE, Some((200, b"file".to_vec())));
    let open = |download| ExamAction::Open { id: "e1".into(), download };
    let kept = document(scene.act(open(true)).await);

    // The limit is read again for a newer file, and the account is resumed.
    scene.script.on(EXAM, 200, exam(2));
    for missing in ["GET /api/client-config", "GET /api/me"] {
        let answer = scene.script.replies.lock().unwrap()[missing].clone();
        scene.script.on(missing, 404, json!({}));
        for download in [false, true] {
            scene.service.config = config::ConfigCache::default();
            scene.service.session.get_mut().token = None;
            scene.script.asked();
            let opened = scene.act(open(download)).await;
            assert!(scene.script.asked().iter().any(|asked| asked == missing));
            if download {
                assert!(matches!(opened, Err(ExamError::Unavailable)), "{missing}");
            } else {
                let opened = document(opened);
                assert_eq!((opened.offline, &opened.path), (true, &kept.path), "{missing}");
            }
            assert!(Path::new(&kept.path).exists(), "{missing}");
        }
        scene.script.reply(missing, answer);
    }
}

/// Every step that finds the file gone erases the copy kept here.
#[tokio::test]
async fn a_file_gone_from_the_service_is_erased() {
    let scene = scene("gone").await;
    let open = || scene.act(ExamAction::Open { id: "e1".into(), download: true });
    scene.script.on(READ_URL, 200, json!({"url": FILE_URL}));
    scene.script.on(SAVED, 200, json!({"examIds": []}));
    scene.script.reply(GET_FILE, Some((200, b"file".to_vec())));
    scene.script.on(EXAM, 200, exam(1));
    let gone = [
        (GET_FILE, Some((404, b"{}".to_vec()))),
        (READ_URL, Some((404, b"{}".to_vec()))),
        (EXAM, Some((404, b"{}".to_vec()))),
    ];
    for (version, (request, reply)) in (2..).zip(gone) {
        let kept = document(open().await);
        assert_eq!(kept.saved, Some(false));
        let before = scene.script.replies.lock().unwrap()[request].clone();
        scene.script.on(EXAM, 200, exam(version));
        scene.script.reply(request, reply);
        assert!(matches!(open().await, Err(ExamError::NotFound)), "{request}");
        assert!(!Path::new(&kept.path).exists(), "{request}");
        scene.script.reply(request, before);
    }

    // Another exam's answer is no answer, and a file over the limit is refused.
    scene.script.on("GET /api/exams/e2", 200, exam(9));
    let other = scene.act(ExamAction::Open { id: "e2".into(), download: false });
    assert!(matches!(other.await, Err(ExamError::Response)));
    scene.script.on(EXAM, 200, exam(20));
    scene.script.reply(GET_FILE, Some((200, vec![0; 4097])));
    assert!(matches!(open().await, Err(ExamError::Response)));
}

/// An expired token is renewed once; a refused account is asked about once,
/// signed out when the service does not allow it, and erased here.
#[tokio::test]
async fn a_refused_request_renews_the_token_or_ends_the_account() {
    const RECHECK: &str = "POST /api/auth/claims/refresh";
    const REPORT: &str = "POST /api/exams/e1/report";
    let scene = scene("account").await;
    let report = || {
        scene.act(ExamAction::Report {
            id: "e1".into(),
            reason: ExamReportReason::WrongInfo,
            detail: " wrong year ".into(),
        })
    };
    scene.script.on(REPORT, 200, json!({}));
    assert!(matches!(report().await, Ok(ExamAnswer::Done)));
    assert_eq!(
        scene.script.sent(REPORT),
        json!({"reason": "wrong_info", "detail": "wrong year"})
    );

    scene
        .script
        .on(REPORT, 403, json!({"code": "auth.not_allowed"}));
    scene.script.on(RECHECK, 200, json!({"allowed": true}));
    scene.script.asked();
    assert!(matches!(report().await, Err(ExamError::Unavailable)));
    assert_eq!(scene.script.asked(), [REPORT, RECHECK, TOKEN, "GET /api/me", REPORT]);

    // One that has to accept the terms waits for the person, who refuses.
    scene
        .script
        .on(RECHECK, 200, json!({"allowed": false, "eligible": true}));
    assert!(matches!(report().await, Err(ExamError::Consent)));
    assert_eq!(scene.vault.load(ACCOUNT).unwrap(), None);
    let known = scene.act(ExamAction::KnownAccount).await;
    let Ok(ExamAnswer::Account(known)) = known else {
        panic!("no account");
    };
    assert_eq!(known.status, ExamAccountStatus::NeedsConsent);
    scene.script.asked();
    assert!(scene.act(ExamAction::Decline).await.is_ok());
    assert_eq!(scene.script.asked(), ["POST /api/auth/discard"]);
}

/// Accepting the terms registers the account and reads its profile with the
/// token issued after it; an answer to nobody's request is refused.
#[tokio::test]
async fn accepting_the_terms_registers_the_account() {
    const REGISTER_ACCOUNT: &str = "POST /api/auth/register";
    let scene = scene("terms").await;
    scene
        .script
        .on("GET /api/me", 200, json!({"profile": null}));
    let Ok(ExamAnswer::Account(account)) = scene.act(ExamAction::Account).await else {
        panic!("no account");
    };
    assert_eq!(account.status, ExamAccountStatus::NeedsConsent);
    scene.script.asked();

    scene.script.on(REGISTER_ACCOUNT, 401, json!({}));
    assert!(matches!(scene.act(ExamAction::AcceptTerms).await, Err(ExamError::Expired)));
    assert_eq!(scene.script.asked(), [REGISTER_ACCOUNT, TOKEN, REGISTER_ACCOUNT]);
    let again = scene.act(ExamAction::AcceptTerms).await;
    assert!(matches!(again, Err(ExamError::InvalidInput)));
}
