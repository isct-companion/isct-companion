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
mod error;
mod form;
mod google;
mod identity;
mod kept;
mod library;
mod model;
mod opening;
mod remote;
mod requests;
mod session;
mod sets;
mod subjects;
mod upload;
mod upload_file;
mod upload_journal;
mod upload_status;
mod version;
pub use error::ExamError;
pub use model::*;

use app_infra::{
    oauth::{code_exchange::OAuthClient, NativeBrowserAuth},
    vault::SecretVault,
};
use app_local::store::DataStore;
use app_rules::text::locale::ContentLanguage;
use client::Client;
use identity::{SavedSession, SessionToken};
use reqwest::Method;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use session::{AccountChanged, Publisher, Session};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const ACCOUNT: &str = "sciencetokyoexam";
/// `discard` is a courtesy to the service; signing out never waits long on it.
const DISCARD_TIMEOUT: Duration = Duration::from_secs(5);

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

/// What a shell provides to connect: the OAuth client and the browser port.
pub struct ExamSignIn {
    pub client: OAuthClient,
    pub browser: Arc<dyn NativeBrowserAuth>,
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
    upload: upload_status::UploadTracker,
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
        let upload =
            upload_status::settled_status(upload_journal::pending_upload(&folder, &session));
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
            upload: upload_status::UploadTracker::new(publisher.clone(), upload),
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
                let ready =
                    tokio::task::spawn_blocking(move || form::upload_readiness(&files, limit))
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

    fn service(&self, method: Method, path: &[&str]) -> Result<reqwest::RequestBuilder, ExamError> {
        let path: Vec<_> = std::iter::once("api").chain(path.iter().copied()).collect();
        self.api.request(client::Endpoint::Site, method, &path)
    }
}

#[cfg(test)]
#[path = "../tests/exam_share.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/exam_share__service.rs"]
mod service_tests;
