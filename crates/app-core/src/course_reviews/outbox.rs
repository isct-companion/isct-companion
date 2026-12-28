//! What waits on this device: reviews not yet sent, the terms' acceptance and
//! texts hidden here. Sealed with a key from the identity's secret, so the
//! file says nothing without it.
use super::ReviewError;
use app_infra::files::durable_replace;
use app_rules::{error::ErrorCode, reviews::ReviewDraft};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Deserialize, PartialEq, Serialize)]
pub(super) struct Waiting {
    pub(super) draft: ReviewDraft,
    /// Why the service refused it. It waits for its author, not for the next
    /// try.
    pub(super) refused: Option<ErrorCode>,
    pub(super) only_new: bool,
}

/// A draft as the service takes it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sending {
    #[serde(flatten)]
    pub(super) draft: ReviewDraft,
    /// It gives way to a review of its subject that is there already.
    pub(super) only_new: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Outbox {
    pub(super) drafts: Vec<Waiting>,
    pub(super) deletes: Vec<String>,
    pub(super) terms_accepted: bool,
    pub(super) hidden: Vec<String>,
}

fn path(folder: &Path) -> PathBuf {
    folder.join("outbox")
}

fn key(secret: &[u8; 32]) -> Result<LessSafeKey, ReviewError> {
    UnboundKey::new(&AES_256_GCM, secret)
        .map(LessSafeKey::new)
        .map_err(|_| ReviewError::Storage)
}

impl Outbox {
    pub(super) fn load(folder: &Path, secret: &[u8; 32]) -> Result<Self, ReviewError> {
        let bytes = match std::fs::read(path(folder)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(_) => return Err(ReviewError::Storage),
        };
        let (nonce, sealed) = bytes
            .split_at_checked(NONCE_LEN)
            .ok_or(ReviewError::Storage)?;
        let mut sealed = sealed.to_vec();
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| ReviewError::Storage)?;
        // Another identity sealed it: what it held was that identity's.
        let Ok(plain) = key(secret)?.open_in_place(nonce, Aad::empty(), &mut sealed) else {
            return Ok(Self::default());
        };
        serde_json::from_slice(plain).map_err(|_| ReviewError::Storage)
    }

    pub(super) fn save(&self, folder: &Path, secret: &[u8; 32]) -> Result<(), ReviewError> {
        std::fs::create_dir_all(folder).map_err(|_| ReviewError::Storage)?;
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| ReviewError::Storage)?;
        let mut sealed = serde_json::to_vec(self).map_err(|_| ReviewError::Storage)?;
        key(secret)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut sealed,
            )
            .map_err(|_| ReviewError::Storage)?;
        let mut bytes = nonce.to_vec();
        bytes.extend(sealed);
        durable_replace(&path(folder), &bytes).map_err(|_| ReviewError::Storage)
    }

    /// The drafts the next try sends.
    pub(super) fn sendable(&self) -> Vec<Sending> {
        let waiting = self.drafts.iter().filter(|item| item.refused.is_none());
        let sending = waiting.map(|item| Sending {
            draft: item.draft.clone(),
            only_new: item.only_new,
        });
        sending.collect()
    }

    pub(super) fn nothing_to_send(&self) -> bool {
        self.deletes.is_empty() && self.drafts.iter().all(|item| item.refused.is_some())
    }

    /// Puts `draft` in line in place of an earlier one of its subject.
    pub(super) fn put(&mut self, draft: ReviewDraft, only_new: bool) {
        self.deletes.retain(|subject| *subject != draft.subject);
        self.drafts
            .retain(|item| item.draft.subject != draft.subject);
        self.drafts.push(Waiting { draft, refused: None, only_new });
    }
}
