//! Past exams: the client of the ScienceTokyoExam sharing service, with its
//! account, its files on disk and its uploads. Whole in one place; nothing
//! else in Core knows the service.
// A demo build answers every action from its scene (`demo`), which leaves
// this client open but unused there.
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
use reqwest::{Method, RequestBuilder};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use session::{AccountChanged, Publisher, Session};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};
use subjects::SubjectQuery;
use tokio::sync::{Mutex, MutexGuard};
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

    /// Performs one action. Subject names in the answer follow the content
    /// language setting.
    pub(crate) async fn act(
        &self,
        action: ExamAction,
        cancel: CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        Ok(match action {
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
            ExamAction::Disconnect => self.disconnect().await?,
            action => match self.kept_answer(&action, store).await? {
                Some(answer) => answer,
                None => self.take_turn(action, cancel, store).await?,
            },
        })
    }

    async fn disconnect(&self) -> Result<ExamAnswer, ExamError> {
        self.cancel();
        let mut turn = Turn {
            share: self,
            session: self.session.lock().await,
            cancel: &CancellationToken::new(),
        };
        let outcome = turn.clear().await;
        *self.generation.lock().map_err(|_| ExamError::Storage)? = CancellationToken::new();
        self.publisher.session(&turn.session);
        outcome?;
        Ok(ExamAnswer::Account(self.publisher.current()))
    }

    /// Runs `action` once it has the session gate, until `cancel` or a
    /// disconnect stops it.
    async fn take_turn(
        &self,
        action: ExamAction,
        cancel: CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        let generation = self
            .generation
            .lock()
            .map_err(|_| ExamError::Storage)?
            .clone();
        let stop = generation.child_token();
        // Authorization owns its platform cleanup, so give it a cancellation
        // signal and let it return before releasing the session gate.
        let run = self.run(action, &stop, store);
        tokio::pin!(run);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                stop.cancel();
                run.await
            }
            result = &mut run => result,
        }
    }

    async fn run(
        &self,
        action: ExamAction,
        cancel: &CancellationToken,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        let session = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(ExamError::Cancelled),
            session = self.session.lock() => session,
        };
        let mut turn = Turn { share: self, session, cancel };
        let result = match action {
            ExamAction::Connect => turn.connect().await,
            ExamAction::Decline => turn.decline().await,
            action => turn.perform(action, store).await,
        };
        let settled = turn.apply_session_error(&result).await;
        self.publisher.session(&turn.session);
        settled?;
        result
    }
}

/// One action's turn at the account. It holds the session gate until it is
/// done, so the next action finds the session as this one left it. What it
/// does stands with its subject: `account`, `requests`, `upload`.
struct Turn<'a> {
    share: &'a ExamShare,
    session: MutexGuard<'a, Session>,
    /// Fires when the caller or a disconnect stops the action.
    cancel: &'a CancellationToken,
}

impl Turn<'_> {
    async fn perform(
        &mut self,
        action: ExamAction,
        store: &DataStore,
    ) -> Result<ExamAnswer, ExamError> {
        let blocked = matches!(self.session.status, ExamAccountStatus::Unsupported);
        if self.session.saved.is_some() || blocked {
            self.check_version().await?;
            if self.session.saved.is_none() {
                self.session.status = ExamAccountStatus::Disconnected;
            }
        }

        match action {
            // An upload says itself which of its steps a cancel may stop.
            ExamAction::Upload { files, draft } => self.upload(files, draft).await,
            ExamAction::RecoverUpload => self.recover_upload().await,
            ExamAction::Account => interrupt(self.cancel, self.account()).await,
            ExamAction::AcceptTerms => interrupt(self.cancel, self.accept_terms()).await,
            ExamAction::DeleteAccount => interrupt(self.cancel, self.delete_account()).await,
            action => {
                let language = remote::content_language(store)?;
                match SubjectQuery::of(&action, store)? {
                    Some(query) => interrupt(self.cancel, self.read_subject(query, language)).await,
                    None => interrupt(self.cancel, self.answer(action, language)).await,
                }
            }
        }
    }

    async fn answer(
        &mut self,
        action: ExamAction,
        language: ContentLanguage,
    ) -> Result<ExamAnswer, ExamError> {
        Ok(match action {
            ExamAction::Search { query } => {
                ExamAnswer::Subjects(self.search(&query, language).await?)
            }
            ExamAction::Open { id, download } => {
                ExamAnswer::Document(self.open(&id, download, language).await?)
            }
            ExamAction::Library => ExamAnswer::Library(self.library(language).await?),
            ExamAction::Save { id, saved } => ExamAnswer::Saved(self.save(&id, saved).await?),
            ExamAction::RemoveDownload { id } => {
                ExamAnswer::Library(self.remove_download(&id, language).await?)
            }
            ExamAction::DeleteSubmission { id } => {
                ExamAnswer::Library(self.delete_submission(&id, language).await?)
            }
            ExamAction::Report { id, reason, detail } => {
                self.report(&id, reason, &detail).await?;
                ExamAnswer::Done
            }
            ExamAction::Requests { mine, cursor } => {
                ExamAnswer::Requests(self.requests(mine, cursor, language).await?)
            }
            ExamAction::CreateRequest { draft } => {
                self.create_request(draft).await?;
                ExamAnswer::Done
            }
            ExamAction::SetRequestOpen { id, open, mine } => {
                ExamAnswer::Requests(self.set_request_open(&id, open, mine, language).await?)
            }
            ExamAction::DeleteRequest { id, mine } => {
                ExamAnswer::Requests(self.delete_request(&id, mine, language).await?)
            }
            ExamAction::UploadForm { start } => {
                ExamAnswer::UploadForm(self.upload_form(start, language).await?)
            }
            ExamAction::EditUpload { form, edit } => {
                ExamAnswer::UploadForm(self.edit_upload(form, edit, language).await?)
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
    }

    /// A read of the service at `path`, to [`Turn::call`].
    fn get(&self, path: &[&str]) -> Result<RequestBuilder, ExamError> {
        self.share.api.site(Method::GET, path)
    }

    /// A change on the service at `path`, to [`Turn::call`].
    fn post(&self, path: &[&str]) -> Result<RequestBuilder, ExamError> {
        self.share.api.site(Method::POST, path)
    }
}

#[cfg(test)]
#[path = "../tests/exam_share.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/exam_share__service.rs"]
mod service_tests;
