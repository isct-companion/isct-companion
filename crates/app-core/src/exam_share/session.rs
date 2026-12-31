//! What this run knows of the account, and what the shells are shown of it.
use super::version::VersionCheck;
use super::*;
use app_infra::lock::Guarded;

pub(super) struct Session {
    pub(super) saved: Option<SavedSession>,
    pub(super) token: Option<SessionToken>,
    pub(super) status: ExamAccountStatus,
    pub(super) version_check: Option<VersionCheck>,
    /// This connection sent `register`, whatever came of it: the account may
    /// be registered now, so it is never `discard`ed.
    pub(super) register_attempted: bool,
}

impl Session {
    /// The account of this session, connected or not yet.
    pub(super) fn account(&self) -> Result<&SavedSession, ExamError> {
        self.saved.as_ref().ok_or(ExamError::SignedOut)
    }

    pub(super) fn token(&self) -> Result<&SessionToken, ExamError> {
        self.token.as_ref().ok_or(ExamError::SignedOut)
    }

    /// Whether the account registered at the service. Only such a one goes on
    /// with what this device kept while the service cannot be reached.
    pub(super) fn is_registered(&self) -> bool {
        self.saved.as_ref().is_some_and(|saved| saved.registered)
    }

    pub(super) fn connected_uid(&self) -> Option<String> {
        let saved = self.saved.as_ref()?;
        matches!(self.status, ExamAccountStatus::Connected).then(|| saved.uid.clone())
    }
}

pub(crate) type AccountChanged = Arc<dyn Fn(ExamAccount) + Send + Sync>;

/// The account as shells last saw it. A change, upload progress included,
/// goes out as `CoreEvent::ExamAccount`, so shells never poll for it.
pub(super) struct Publisher {
    pub(super) changed: AccountChanged,
    pub(super) shown: std::sync::Mutex<ExamAccount>,
    /// The connected account's uid, for what is read outside the session gate.
    pub(super) uid: std::sync::Mutex<Option<String>>,
}

impl Publisher {
    pub(super) fn current(&self) -> ExamAccount {
        self.shown.guard().clone()
    }

    pub(super) fn connected_uid(&self) -> Option<String> {
        self.uid.guard().clone()
    }

    pub(super) fn session(&self, session: &Session) {
        *self.uid.guard() = session.connected_uid();
        self.change(|shown| {
            shown.status = session.status.clone();
            shown.email = session.saved.as_ref().map(|saved| saved.email.clone());
        });
    }

    pub(super) fn upload(&self, upload: ExamUploadStatus) {
        self.change(|shown| shown.upload = upload);
    }

    fn change(&self, edit: impl FnOnce(&mut ExamAccount)) {
        let mut shown = self.shown.guard();
        let before = shown.clone();
        edit(&mut shown);
        if *shown != before {
            // Events are hints: a shell reads the account when it shows it.
            (self.changed)(shown.clone());
        }
    }
}
