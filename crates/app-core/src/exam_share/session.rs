//! What this run knows of the account, and what the shells are shown of it.
use super::version::VersionCheck;
use super::*;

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
        self.shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(super) fn connected_uid(&self) -> Option<String> {
        self.uid
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(super) fn session(&self, session: &Session) {
        *self
            .uid
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = session.connected_uid();
        self.change(|shown| {
            shown.status = session.status.clone();
            shown.email = session.saved.as_ref().map(|saved| saved.email.clone());
        });
    }

    pub(super) fn upload(&self, upload: ExamUploadStatus) {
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
