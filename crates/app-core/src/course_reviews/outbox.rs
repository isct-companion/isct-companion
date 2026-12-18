//! What waits on this device: reviews not yet sent, the terms' acceptance and
//! texts hidden here. Sealed with a key from the identity's secret, so the
//! file says nothing without it.
use super::{model::ReviewDraft, ReviewError};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Outbox {
    #[serde(default)]
    pub(super) drafts: Vec<ReviewDraft>,
    #[serde(default)]
    pub(super) deletes: Vec<String>,
    #[serde(default)]
    pub(super) terms_accepted: bool,
    #[serde(default)]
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(ReviewError::Storage),
        };
        if bytes.len() < NONCE_LEN {
            return Err(ReviewError::Storage);
        }
        let (nonce, sealed) = bytes.split_at(NONCE_LEN);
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
        SystemRandom::new().fill(&mut nonce).map_err(|_| ReviewError::Storage)?;
        let mut sealed = serde_json::to_vec(self).map_err(|_| ReviewError::Storage)?;
        key(secret)?
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut sealed)
            .map_err(|_| ReviewError::Storage)?;
        let mut bytes = nonce.to_vec();
        bytes.extend(sealed);
        let temporary = folder.join("outbox.new");
        std::fs::write(&temporary, bytes).map_err(|_| ReviewError::Storage)?;
        std::fs::rename(temporary, path(folder)).map_err(|_| ReviewError::Storage)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.drafts.is_empty() && self.deletes.is_empty()
    }
}
