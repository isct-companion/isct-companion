//! The identity where it is kept: one item in this device's vault, and a copy
//! in the person's private files at the LMS that brings it to their other
//! devices. The copy never passes through the app's own services.
use super::{
    keys::{Blinding, Certificate, IdentitySecret},
    IdentityError,
};
use app_infra::vault::SecretVault;
use serde::{Deserialize, Serialize};

const DEVICE: &str = "anonymous-identity";
/// The LMS copy's name says whose it is where the person meets it: in the
/// file picker of a hand-in.
pub(crate) const COPY_NAME: &str = "IsctCompanion-anonymous-identity.json";
const COPY_FORMAT: u32 = 1;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Identity {
    pub(crate) secret: IdentitySecret,
    /// The Moodle user whose private files hold the copy.
    pub(super) lms_user: u64,
    pub(super) proof: Proof,
}

/// How far the pen's certificate is.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Proof {
    /// Asked for; signing in again finishes it with the same pen.
    Waiting(Blinding),
    /// `registered`: the review service knows the pen.
    Certified {
        certificate: Certificate,
        registered: bool,
    },
}

/// The copy at the LMS. It is written before the certificate is asked for, so
/// it holds what finishes that; once the review service knows the pen, the
/// secret alone brings the certificate back.
#[derive(Deserialize, Serialize)]
pub(super) struct LmsCopy {
    format: u32,
    pub(super) secret: IdentitySecret,
    pub(super) blinding: Option<Blinding>,
}

impl LmsCopy {
    pub(super) fn of(identity: &Identity) -> Result<Vec<u8>, IdentityError> {
        let blinding = match &identity.proof {
            Proof::Waiting(blinding) => Some(blinding.clone()),
            Proof::Certified { .. } => None,
        };
        serde_json::to_vec(&Self {
            format: COPY_FORMAT,
            secret: identity.secret.clone(),
            blinding,
        })
        .map_err(|_| IdentityError::Storage)
    }

    /// None for a file this app did not write.
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes)
            .ok()
            .filter(|copy: &Self| copy.format == COPY_FORMAT)
    }
}

pub(super) fn load(vault: &dyn SecretVault) -> Result<Option<Identity>, IdentityError> {
    vault
        .load(DEVICE)
        .map_err(|_| IdentityError::Storage)?
        .map(|text| serde_json::from_str(&text).map_err(|_| IdentityError::Storage))
        .transpose()
}

pub(super) fn save(vault: &dyn SecretVault, identity: &Identity) -> Result<(), IdentityError> {
    let text = serde_json::to_string(identity).map_err(|_| IdentityError::Storage)?;
    vault
        .store(DEVICE, &text)
        .map_err(|_| IdentityError::Storage)
}

pub(super) fn erase(vault: &dyn SecretVault) -> Result<(), IdentityError> {
    vault.delete(DEVICE).map_err(|_| IdentityError::Storage)
}
