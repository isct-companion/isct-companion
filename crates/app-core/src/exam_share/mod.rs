//! Past exams: the client of the ScienceTokyoExam sharing service, with its
//! account, its files on disk and its uploads. Whole in one place; nothing
//! else in Core knows the service.
// A demo build answers every action from its scene (`demo`), which leaves
// this client unused there.
#![cfg_attr(feature = "demo", allow(dead_code))]
mod account;
mod cache;
mod client;
mod config;
#[cfg(feature = "demo")]
pub(crate) mod demo;
mod form;
mod google;
mod identity;
mod kept;
mod library;
mod model;
mod remote;
mod sets;
mod subjects;
mod upload;
mod upload_file;
pub use model::*;

use app_infra::{
    oauth::{code_exchange::OAuthClient, NativeBrowserAuth, OAuthError},
    vault::SecretVault,
};
use app_local::store::DataStore;
use app_rules::error::{Coded, ErrorCode};
use app_rules::text::locale::ContentLanguage;
use app_rules::views::search::subject_codes;
use app_rules::workspace::rows;
use client::Client;
use identity::{SavedSession, SessionToken};
use reqwest::Method;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const ACCOUNT: &str = "sciencetokyoexam";
const VERSION_RETRY: Duration = Duration::from_secs(60);
/// `discard` is a courtesy to the service; signing out never waits long on it.
const DISCARD_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum ExamError {
    #[error("The ScienceTokyoExam request failed at the transport layer")]
    Network,
    #[error("The ScienceTokyoExam request timed out")]
    Timeout,
    #[error("The ScienceTokyoExam service is temporarily unavailable")]
    Unavailable,
    #[error("The ScienceTokyoExam API is incompatible with this app version")]
    Unsupported,
    #[error("ScienceTokyoExam returned an invalid response")]
    Response,
    #[error("No ScienceTokyoExam account is connected")]
    SignedOut,
    #[error("The ScienceTokyoExam authorization expired")]
    Expired,
    #[error("The ScienceTokyoExam account is not allowed")]
    Denied,
    #[error("The ScienceTokyoExam account needs to accept the terms")]
    Consent,
    #[error("The ScienceTokyoExam account has administrator privileges")]
    Administrator,
    #[error("The email address belongs to another ScienceTokyoExam account")]
    EmailTaken,
    #[error("The ScienceTokyoExam item is missing")]
    NotFound,
    #[error("The ScienceTokyoExam subject is missing")]
    SubjectNotFound,
    #[error("ScienceTokyoExam rejected the action")]
    Rejected,
    #[error("The teacher asked ScienceTokyoExam not to share this course's materials")]
    SharingBlocked,
    #[error("The Google identity could not be verified")]
    Identity,
    #[error("ScienceTokyoExam local storage could not be accessed")]
    Storage,
    #[error("The ScienceTokyoExam operation was cancelled")]
    Cancelled,
    #[error("This ScienceTokyoExam document has already been reported")]
    AlreadyReported,
    #[error("The ScienceTokyoExam daily request limit was reached")]
    Quota,
    #[error("The ScienceTokyoExam input is invalid")]
    InvalidInput,
    #[error("Choose at least one file to upload")]
    UploadNoFiles,
    #[error("The upload names no subject")]
    UploadSubject,
    #[error("The upload's teachers were refused")]
    UploadTeacher,
    #[error("The upload's academic year was refused")]
    UploadYear,
    #[error("The upload's occasion was refused")]
    UploadOccasion,
    #[error("The upload's occasion number was refused")]
    UploadOccasionNumber,
    #[error("The upload's role was refused")]
    UploadRole,
    #[error("A subject or teacher of the upload no longer exists")]
    UploadNotFound,
    #[error("The upload note exceeds the length limit")]
    UploadNoteLength,
    #[error("The selected upload files could not be prepared")]
    UploadFile,
    #[error("Only images can be combined into one upload")]
    UploadMixed,
    #[error("The upload exceeds the file size limit")]
    UploadSize,
    #[error("ScienceTokyoExam already has this material")]
    UploadDuplicate,
    #[error("The ScienceTokyoExam upload limit was reached")]
    UploadQuota,
    #[error("The upload result needs to be recovered")]
    UploadPending,
    #[error("The uploaded file is still referenced")]
    UploadInUse,
    #[error("The upload is already registered")]
    UploadRegistered,
}

// A failure anyone meets the same way everywhere (offline, timed out, this
// device's storage, cancelled, a malformed request) takes the shared code;
// only a failure the person acts on differently on this service gets an
// `exam-share-` code of its own.
impl Coded for ExamError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Network => ErrorCode::Network,
            Self::Timeout => ErrorCode::Timeout,
            Self::Unavailable | Self::Response => ErrorCode::Unavailable,
            Self::Storage => ErrorCode::Storage,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::InvalidInput => ErrorCode::InvalidInput,
            Self::Unsupported => ErrorCode::ExamShareUnsupported,
            Self::SignedOut => ErrorCode::ExamShareSignedOut,
            Self::Expired => ErrorCode::ExamShareExpired,
            Self::Denied => ErrorCode::ExamShareDenied,
            Self::Consent => ErrorCode::ExamShareConsent,
            Self::Administrator => ErrorCode::ExamShareAdministrator,
            Self::EmailTaken => ErrorCode::ExamShareEmailTaken,
            Self::NotFound | Self::SubjectNotFound => ErrorCode::ExamShareNotFound,
            Self::Rejected => ErrorCode::ExamShareRejected,
            Self::SharingBlocked => ErrorCode::ExamShareSharingBlocked,
            Self::Identity => ErrorCode::ExamShareIdentity,
            Self::AlreadyReported => ErrorCode::ExamShareAlreadyReported,
            Self::Quota => ErrorCode::ExamShareQuota,
            Self::UploadNoFiles => ErrorCode::ExamShareUploadNoFiles,
            Self::UploadSubject => ErrorCode::ExamShareUploadSubject,
            Self::UploadTeacher => ErrorCode::ExamShareUploadTeacher,
            Self::UploadYear => ErrorCode::ExamShareUploadYear,
            Self::UploadOccasion => ErrorCode::ExamShareUploadOccasion,
            Self::UploadOccasionNumber => ErrorCode::ExamShareUploadOccasionNumber,
            Self::UploadRole => ErrorCode::ExamShareUploadRole,
            Self::UploadNotFound => ErrorCode::ExamShareUploadNotFound,
            Self::UploadNoteLength => ErrorCode::ExamShareUploadNoteLength,
            Self::UploadFile => ErrorCode::ExamShareUploadFile,
            Self::UploadMixed => ErrorCode::ExamShareUploadMixed,
            Self::UploadSize => ErrorCode::ExamShareUploadSize,
            Self::UploadDuplicate => ErrorCode::ExamShareUploadDuplicate,
            Self::UploadQuota => ErrorCode::ExamShareUploadQuota,
            Self::UploadPending | Self::UploadInUse | Self::UploadRegistered => {
                ErrorCode::ExamShareUploadPending
            }
        }
    }
}

/// Check the staged file selection against `limit`, the service's size for
/// one material when known, without preparing a PDF or contacting the
/// service. The service checks the draft when it is sent.
fn upload_readiness(files: &[ExamUploadFile], limit: Option<u64>) -> ExamUploadReadiness {
    let reason_key = upload_file::validate_selection(files, limit.unwrap_or(u64::MAX))
        .err()
        .map(|error| format!("error.{}", error.code().name()));
    ExamUploadReadiness { reason_key }
}

impl ExamError {
    fn temporarily_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable | Self::Network | Self::Timeout)
    }

    /// The service refused what was sent, so sending it again is refused
    /// too: an upload it refused leaves an orphaned file to roll back. Every
    /// other failure either may have reached the service unseen, ended the
    /// session or stopped here. No wildcard, so each new variant is placed.
    fn refused_by_service(&self) -> bool {
        match self {
            Self::Network
            | Self::Timeout
            | Self::Unavailable
            | Self::Response
            | Self::Unsupported
            | Self::SignedOut
            | Self::Expired
            | Self::Denied
            | Self::Consent
            | Self::Administrator
            | Self::EmailTaken
            | Self::Identity
            | Self::Storage
            | Self::Cancelled
            | Self::UploadPending
            | Self::UploadInUse
            | Self::UploadRegistered => false,
            Self::NotFound
            | Self::SubjectNotFound
            | Self::Rejected
            | Self::SharingBlocked
            | Self::AlreadyReported
            | Self::Quota
            | Self::InvalidInput
            | Self::UploadNoFiles
            | Self::UploadSubject
            | Self::UploadTeacher
            | Self::UploadYear
            | Self::UploadOccasion
            | Self::UploadOccasionNumber
            | Self::UploadRole
            | Self::UploadNotFound
            | Self::UploadNoteLength
            | Self::UploadFile
            | Self::UploadMixed
            | Self::UploadSize
            | Self::UploadDuplicate
            | Self::UploadQuota => true,
        }
    }
}

impl From<OAuthError> for ExamError {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Cancelled => Self::Cancelled,
            OAuthError::Timeout => Self::Timeout,
            OAuthError::Configuration => Self::Unavailable,
            _ => Self::Identity,
        }
    }
}

/// Run `work` unless `cancel` fires first.
async fn interrupt<T>(
    cancel: &CancellationToken,
    work: impl std::future::Future<Output = Result<T, ExamError>>,
) -> Result<T, ExamError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ExamError::Cancelled),
        result = work => result,
    }
}

pub(crate) type AccountChanged = Arc<dyn Fn(ExamAccount) + Send + Sync>;

/// The account as shells last saw it. A change, upload progress included,
/// goes out as `CoreEvent::ExamAccount`, so shells never poll for it.
pub(super) struct Publisher {
    changed: AccountChanged,
    shown: std::sync::Mutex<ExamAccount>,
    /// The connected account's uid, for what is read outside the session gate.
    uid: std::sync::Mutex<Option<String>>,
}

impl Publisher {
    fn current(&self) -> ExamAccount {
        self.shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn connected_uid(&self) -> Option<String> {
        self.uid
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn session(&self, session: &Session) {
        *self
            .uid
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = session.connected_uid();
        self.change(|shown| {
            shown.status = session.status.clone();
            shown.email = session.saved.as_ref().map(|saved| saved.email.clone());
        });
    }

    fn upload(&self, upload: ExamUploadStatus) {
        self.change(|shown| shown.upload = upload);
    }

    fn change(&self, edit: impl FnOnce(&mut ExamAccount)) {
        let mut shown = self
            .shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = shown.clone();
        edit(&mut shown);
        if *shown != before {
            // Events are hints: a shell reads the account when it shows it.
            (self.changed)(shown.clone());
        }
    }
}

/// What a shell provides to connect: the OAuth client and the browser port.
pub struct ExamSignIn {
    pub client: OAuthClient,
    pub browser: Arc<dyn NativeBrowserAuth>,
}

struct Session {
    saved: Option<SavedSession>,
    token: Option<SessionToken>,
    status: ExamAccountStatus,
    version_check: Option<VersionCheck>,
    /// This connection sent `register`, whatever came of it: the account may
    /// be registered now, so it is never `discard`ed.
    register_attempted: bool,
}

impl Session {
    fn connected_uid(&self) -> Option<String> {
        let saved = self.saved.as_ref()?;
        matches!(self.status, ExamAccountStatus::Connected).then(|| saved.uid.clone())
    }
}

pub struct ExamShare {
    api: Client,
    version: String,
    vault: Arc<dyn SecretVault>,
    folder: PathBuf,
    session: Mutex<Session>,
    /// Outside the session gate, which an upload or a sign-in holds for long.
    config: config::ConfigCache,
    /// Absent when this build has no OAuth client configured.
    sign_in: Option<ExamSignIn>,
    upload: upload::UploadTracker,
    publisher: Arc<Publisher>,
    // Cancellation travels with a connection generation. Disconnect cancels
    // the generation before waiting for the gate to clear the vault.
    generation: std::sync::Mutex<CancellationToken>,
}

impl ExamShare {
    pub(crate) fn new(
        vault: Arc<dyn SecretVault>,
        folder: PathBuf,
        version: String,
        sign_in: Option<ExamSignIn>,
        changed: AccountChanged,
    ) -> Result<Self, ExamError> {
        let api = Client::new(version.clone())?;
        let saved = Self::stored_session(vault.as_ref(), &folder)?;
        let status = if saved.is_some() {
            ExamAccountStatus::Connected
        } else {
            ExamAccountStatus::Disconnected
        };
        let session = Session {
            saved,
            token: None,
            status,
            version_check: None,
            register_attempted: false,
        };
        let upload = upload::settled_status(upload::pending_upload(&folder, &session));
        let publisher = Arc::new(Publisher {
            changed,
            shown: std::sync::Mutex::new(ExamAccount {
                status: session.status.clone(),
                email: session.saved.as_ref().map(|saved| saved.email.clone()),
                upload,
            }),
            uid: std::sync::Mutex::new(session.connected_uid()),
        });
        Ok(Self {
            api,
            version,
            vault,
            folder,
            session: Mutex::new(session),
            config: config::ConfigCache::default(),
            sign_in,
            upload: upload::UploadTracker::new(publisher.clone(), upload),
            publisher,
            generation: std::sync::Mutex::new(CancellationToken::new()),
        })
    }

    #[cfg(target_os = "ios")]
    fn stored_session(
        vault: &dyn SecretVault,
        folder: &std::path::Path,
    ) -> Result<Option<SavedSession>, ExamError> {
        if folder.join("installation").is_file() {
            return Self::load_session(vault);
        }
        // iOS keeps Keychain items across a reinstall that removed the data
        // folder; such a session belongs to an earlier installation.
        vault.delete(ACCOUNT).map_err(|_| ExamError::Storage)?;
        std::fs::create_dir_all(folder).map_err(|_| ExamError::Storage)?;
        std::fs::write(folder.join("installation"), []).map_err(|_| ExamError::Storage)?;
        Ok(None)
    }

    #[cfg(not(target_os = "ios"))]
    fn stored_session(
        vault: &dyn SecretVault,
        _folder: &std::path::Path,
    ) -> Result<Option<SavedSession>, ExamError> {
        Self::load_session(vault)
    }

    /// The registered account the vault keeps. 1.4.0 also kept one on the
    /// consent page, which a restart starts over: it is dropped.
    fn load_session(vault: &dyn SecretVault) -> Result<Option<SavedSession>, ExamError> {
        let saved: Option<SavedSession> = vault
            .load(ACCOUNT)
            .map_err(|_| ExamError::Storage)?
            .map(|encoded| serde_json::from_str(&encoded))
            .transpose()
            .map_err(|_| ExamError::Storage)?;
        if saved.as_ref().is_some_and(|saved| !saved.registered) {
            vault.delete(ACCOUNT).map_err(|_| ExamError::Storage)?;
            return Ok(None);
        }
        Ok(saved)
    }

    pub(crate) fn clean_cached_materials(&self, now: SystemTime) -> Result<(), ExamError> {
        let Ok(_session) = self.session.try_lock() else {
            return Ok(());
        };
        cache::clean_root(&self.folder, now)
    }

    pub fn cancel(&self) {
        if let Ok(generation) = self.generation.lock() {
            generation.cancel();
        }
    }

    /// Perform one action. Subject names in the answer follow the content
    /// language setting.
    pub(crate) async fn act(
        &self,
        action: ExamAction,
        cancel: CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        let answer = match action {
            // These answer without waiting for the session gate: the first
            // four ask nothing of the account, the others stop work that
            // holds the gate.
            ExamAction::KnownAccount => ExamAnswer::Account(self.publisher.current()),
            ExamAction::Site => ExamAnswer::Site(client::site_pages()),
            ExamAction::Choices => ExamAnswer::Choices(self.choices().await?),
            ExamAction::UploadReadiness { files } => {
                let limit = self.last_upload_limit().await;
                let ready = tokio::task::spawn_blocking(move || upload_readiness(&files, limit))
                    .await
                    .map_err(|_| ExamError::Storage)?;
                ExamAnswer::UploadReadiness(ready)
            }
            ExamAction::CancelUpload => {
                self.upload.cancel()?;
                ExamAnswer::Done
            }
            ExamAction::CancelConnect => {
                let mut generation = self.generation.lock().map_err(|_| ExamError::Storage)?;
                generation.cancel();
                *generation = CancellationToken::new();
                ExamAnswer::Done
            }
            ExamAction::Disconnect => {
                self.cancel();
                let mut session = self.session.lock().await;
                let outcome = self.clear(&mut session).await;
                *self.generation.lock().map_err(|_| ExamError::Storage)? = CancellationToken::new();
                self.publisher.session(&session);
                outcome?;
                ExamAnswer::Account(self.publisher.current())
            }
            action => {
                if let Some(answer) = self.kept_answer(&action, store).await? {
                    return Ok(answer);
                }
                let generation = self
                    .generation
                    .lock()
                    .map_err(|_| ExamError::Storage)?
                    .clone();
                let operation = generation.child_token();
                let wake = operation.clone();
                // Authorization owns its platform cleanup, so give it a
                // cancellation signal and let it return before releasing the
                // session gate.
                let run = self.run(action, &operation, store);
                tokio::pin!(run);
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => { wake.cancel(); run.await }
                    result = &mut run => result,
                }?
            }
        };
        Ok(answer)
    }

    async fn run(
        &self,
        action: ExamAction,
        cancel: &CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        let mut session = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(ExamError::Cancelled),
            lock = self.session.lock() => lock,
        };
        let result = match action {
            ExamAction::Connect => self.connect(&mut session, cancel).await,
            ExamAction::Decline => self.decline(&mut session, cancel).await,
            action => self.perform(&mut session, action, cancel, store).await,
        };
        let settled = self.apply_session_error(&mut session, &result).await;
        self.publisher.session(&session);
        settled?;
        result
    }

    fn account_answer(&self, session: &Session) -> ExamAnswer {
        self.publisher.session(session);
        ExamAnswer::Account(self.publisher.current())
    }

    async fn perform(
        &self,
        session: &mut Session,
        action: ExamAction,
        cancel: &CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        if session.saved.is_some() || matches!(session.status, ExamAccountStatus::Unsupported) {
            self.check_version_for_action(session, cancel).await?;
            if session.saved.is_none() {
                session.status = ExamAccountStatus::Disconnected;
            }
        }
        let answer = match action {
            ExamAction::Upload { files, draft } => {
                return self.upload(session, files, draft, cancel).await;
            }
            ExamAction::RecoverUpload => return self.recover_upload(session, cancel).await,
            ExamAction::Account => return interrupt(cancel, self.account(session)).await,
            ExamAction::AcceptTerms => return interrupt(cancel, self.accept_terms(session)).await,
            ExamAction::DeleteAccount => {
                return interrupt(cancel, self.delete_account(session)).await
            }
            action => action,
        };
        let language = remote::content_language(store)?;
        if let Some(query) = subjects::SubjectQuery::of(&answer, store)? {
            return interrupt(cancel, self.read_subject(session, query, language)).await;
        }
        interrupt(cancel, async {
            Ok(match answer {
                ExamAction::Search { query } => {
                    ExamAnswer::Subjects(self.search(session, &query, language).await?)
                }
                ExamAction::Open { id, download } => {
                    ExamAnswer::Document(self.open(session, &id, download, language).await?)
                }
                ExamAction::Library => ExamAnswer::Library(self.library(session, language).await?),
                ExamAction::Save { id, saved } => {
                    ExamAnswer::Saved(self.save(session, &id, saved).await?)
                }
                ExamAction::RemoveDownload { id } => {
                    ExamAnswer::Library(self.remove_download(session, &id, language).await?)
                }
                ExamAction::DeleteSubmission { id } => {
                    ExamAnswer::Library(self.delete_submission(session, &id, language).await?)
                }
                ExamAction::Report { id, reason, detail } => {
                    self.report(session, &id, reason, &detail).await?;
                    ExamAnswer::Done
                }
                ExamAction::Requests { mine, cursor } => {
                    ExamAnswer::Requests(self.requests(session, mine, cursor, language).await?)
                }
                ExamAction::CreateRequest { draft } => {
                    self.create_request(session, draft).await?;
                    ExamAnswer::Done
                }
                ExamAction::SetRequestOpen { id, open, mine } => ExamAnswer::Requests(
                    self.set_request_open(session, &id, open, mine, language)
                        .await?,
                ),
                ExamAction::DeleteRequest { id, mine } => {
                    ExamAnswer::Requests(self.delete_request(session, &id, mine, language).await?)
                }
                ExamAction::UploadForm { start } => {
                    ExamAnswer::UploadForm(self.upload_form(session, start, language).await?)
                }
                ExamAction::EditUpload { form, edit } => {
                    ExamAnswer::UploadForm(self.edit_upload(session, form, edit, language).await?)
                }
                // Answered before reaching here.
                ExamAction::KnownAccount
                | ExamAction::Site
                | ExamAction::Subject { .. }
                | ExamAction::CourseSubject { .. }
                | ExamAction::Choices
                | ExamAction::DeleteAccount
                | ExamAction::Decline
                | ExamAction::CancelUpload
                | ExamAction::CancelConnect
                | ExamAction::Disconnect
                | ExamAction::Connect
                | ExamAction::Upload { .. }
                | ExamAction::UploadReadiness { .. }
                | ExamAction::RecoverUpload
                | ExamAction::Account
                | ExamAction::AcceptTerms => return Err(ExamError::InvalidInput),
            })
        })
        .await
    }

    async fn check_version_for_action(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<(), ExamError> {
        let result = interrupt(cancel, self.check_version(session)).await;
        self.apply_session_error(session, &result).await?;
        result
    }

    async fn check_version(&self, session: &mut Session) -> Result<(), ExamError> {
        let now = SystemTime::now();
        if let Some(check) = session
            .version_check
            .as_ref()
            .filter(|check| check.is_fresh(now))
        {
            return check.result();
        }
        let config = self.config().await;
        let (compatible, max_age) = match config {
            Ok(config) => (
                compatible_version(&self.version, config::min_app_version(&config)?)?,
                config::MAX_AGE,
            ),
            Err(error)
                if error.temporarily_unavailable()
                    && session.saved.as_ref().is_some_and(|saved| saved.registered) =>
            {
                // A failed refresh does not lock out a previously registered
                // account offline, or override a known minimum that blocked it.
                (
                    session
                        .version_check
                        .as_ref()
                        .is_none_or(|known| known.compatible),
                    VERSION_RETRY,
                )
            }
            Err(error) => return Err(error),
        };
        let check = VersionCheck {
            checked_at: SystemTime::now(),
            compatible,
            max_age,
        };
        let result = check.result();
        session.version_check = Some(check);
        result
    }

    fn service(&self, method: Method, path: &[&str]) -> Result<reqwest::RequestBuilder, ExamError> {
        let path: Vec<_> = std::iter::once("api").chain(path.iter().copied()).collect();
        self.api.request(client::Endpoint::Site, method, &path)
    }
}

struct VersionCheck {
    checked_at: SystemTime,
    compatible: bool,
    max_age: Duration,
}

impl VersionCheck {
    fn is_fresh(&self, now: SystemTime) -> bool {
        now.duration_since(self.checked_at)
            .is_ok_and(|age| age < self.max_age)
    }

    fn result(&self) -> Result<(), ExamError> {
        self.compatible.then_some(()).ok_or(ExamError::Unsupported)
    }
}

fn compatible_version(current: &str, minimum: Option<&str>) -> Result<bool, ExamError> {
    let Some(minimum) = minimum else {
        return Ok(true);
    };
    let current = current
        .split(['-', '+'])
        .next()
        .ok_or(ExamError::Response)?;
    let current = semver::Version::parse(current).map_err(|_| ExamError::Response)?;
    let minimum = semver::Version::parse(minimum).map_err(|_| ExamError::Response)?;
    Ok(current >= minimum)
}

/// The subject codes and class a local course is looked up by.
fn course_subject(
    store: &DataStore,
    course_id: &str,
) -> Result<(Vec<String>, Option<u32>), ExamError> {
    let (workspace, school, _) = store
        .view(&["courses", "lmsCourses"].into())
        .map_err(|_| ExamError::Storage)?;
    let course = rows::by_id(&workspace.courses, course_id).ok_or(ExamError::NotFound)?;
    let codes = subject_codes(&workspace, &school, course);
    let offering = course.offering_id.as_ref();
    let class_id = offering.and_then(|id| id.parse().ok());
    Ok((codes, class_id))
}

#[cfg(test)]
#[path = "../tests/exam_share.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/exam_share__service.rs"]
mod service_tests;

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        ExamSubject::decl(cfg),
        ExamTeacher::decl(cfg),
        ExamClass::decl(cfg),
        ExamDocument::decl(cfg),
        ExamSubjectPage::decl(cfg),
        ExamSet::decl(cfg),
        ExamRequest::decl(cfg),
        ExamRequestCursor::decl(cfg),
        ExamRequestPage::decl(cfg),
        ExamRequestDraft::decl(cfg),
        ExamLocalDocument::decl(cfg),
        ExamLibrary::decl(cfg),
        ExamAccountStatus::decl(cfg),
        ExamAccount::decl(cfg),
        ExamReportReason::decl(cfg),
        ExamUploadFile::decl(cfg),
        ExamNewTeacher::decl(cfg),
        ExamUploadDraft::decl(cfg),
        ExamRole::decl(cfg),
        ExamOccasion::decl(cfg),
        ExamFreshness::decl(cfg),
        ExamProvenance::decl(cfg),
        ExamAnswerSource::decl(cfg),
        ExamRoleChoice::decl(cfg),
        ExamChoices::decl(cfg),
        ExamSitePages::decl(cfg),
        ExamLimits::decl(cfg),
        ExamUploadSubject::decl(cfg),
        ExamUploadForm::decl(cfg),
        ExamUploadReadiness::decl(cfg),
        ExamUploadStart::decl(cfg),
        ExamUploadEdit::decl(cfg),
        ExamUploadPhase::decl(cfg),
        ExamUploadStatus::decl(cfg),
        ExamAction::decl(cfg),
        ExamAnswer::decl(cfg),
    ]
}
