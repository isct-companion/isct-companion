//! The identity in the vault. The device item holds the secret and its
//! certificate; on Apple devices a second, synchronized item holds the same
//! once a certificate exists. A waiting signature has an item of its own, so
//! no item outgrows Windows' limit.
use super::{
    keys::{Blinding, Certificate, IdentitySecret, Purpose},
    IdentityError,
};
use app_infra::vault::SecretVault;
use serde::{Deserialize, Serialize};

pub(super) const DEVICE: &str = "anonymous-identity";
pub(super) const SYNCED: &str = "anonymous-identity-synced";
pub(super) const PENDING: &str = "anonymous-identity-pending";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    secret: String,
    certificate: Option<String>,
    #[serde(default)]
    registered: bool,
}

/// The device item after a full reset: the synchronized identity stays in
/// iCloud Keychain, and this device no longer uses it until asked.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Unused {
    unused: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pending {
    pub(super) purpose: Purpose,
    pub(super) blinding: Blinding,
    /// A replacement's first signing day.
    pub(super) from: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Identity {
    pub(crate) secret: IdentitySecret,
    pub(crate) certificate: Option<Certificate>,
    pub(crate) registered: bool,
}

pub(super) enum Device {
    Empty,
    Unused,
    Held(Identity),
}

fn read<T: for<'a> Deserialize<'a>>(
    vault: &dyn SecretVault,
    account: &str,
) -> Result<Option<T>, IdentityError> {
    vault
        .load(account)
        .map_err(|_| IdentityError::Storage)?
        .map(|text| serde_json::from_str(&text).map_err(|_| IdentityError::Storage))
        .transpose()
}

fn identity(saved: Saved) -> Result<Identity, IdentityError> {
    Ok(Identity {
        secret: IdentitySecret::decode(&saved.secret)?,
        certificate: saved
            .certificate
            .as_deref()
            .map(Certificate::decode)
            .transpose()?,
        registered: saved.registered,
    })
}

/// The synchronized item wins over this device's when they differ: another
/// device of the same person may have replaced the identity.
pub(super) fn device(vault: &dyn SecretVault) -> Result<Device, IdentityError> {
    if read::<Unused>(vault, DEVICE)
        .ok()
        .flatten()
        .is_some_and(|item| item.unused)
    {
        return Ok(Device::Unused);
    }
    let Some(saved) = read::<Saved>(vault, DEVICE)? else {
        return Ok(Device::Empty);
    };
    let mut held = identity(saved)?;
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        if let Some(synced) = synced(vault)? {
            if synced.secret != held.secret {
                held = synced;
                save(vault, &held)?;
            }
        }
    }
    Ok(Device::Held(held))
}

pub(super) fn synced(vault: &dyn SecretVault) -> Result<Option<Identity>, IdentityError> {
    if !cfg!(any(target_os = "macos", target_os = "ios")) {
        return Ok(None);
    }
    read::<Saved>(vault, SYNCED)?.map(identity).transpose()
}

pub(super) fn save(vault: &dyn SecretVault, identity: &Identity) -> Result<(), IdentityError> {
    let saved = Saved {
        secret: identity.secret.encode(),
        certificate: identity.certificate.as_ref().map(Certificate::encode),
        registered: identity.registered,
    };
    let text = serde_json::to_string(&saved).map_err(|_| IdentityError::Storage)?;
    vault
        .store(DEVICE, &text)
        .map_err(|_| IdentityError::Storage)?;
    // Only a certified identity goes to the other devices.
    if cfg!(any(target_os = "macos", target_os = "ios")) && saved.certificate.is_some() {
        vault
            .store(SYNCED, &text)
            .map_err(|_| IdentityError::Storage)?;
    }
    Ok(())
}

pub(super) fn pending(vault: &dyn SecretVault) -> Result<Option<Pending>, IdentityError> {
    read(vault, PENDING)
}

pub(super) fn set_pending(
    vault: &dyn SecretVault,
    pending: Option<&Pending>,
) -> Result<(), IdentityError> {
    match pending {
        Some(pending) => vault
            .store(PENDING, &serde_json::to_string(pending).map_err(|_| IdentityError::Storage)?),
        None => vault.delete(PENDING),
    }
    .map_err(|_| IdentityError::Storage)
}

/// A full reset: this device's items go; the synchronized one stays, and the
/// device remembers not to use it until asked.
pub(super) fn forget_on_device(vault: &dyn SecretVault) -> Result<(), IdentityError> {
    set_pending(vault, None)?;
    if synced(vault)?.is_some() {
        let unused =
            serde_json::to_string(&Unused { unused: true }).map_err(|_| IdentityError::Storage)?;
        vault
            .store(DEVICE, &unused)
            .map_err(|_| IdentityError::Storage)
    } else {
        vault.delete(DEVICE).map_err(|_| IdentityError::Storage)
    }
}

/// Deleting the identity: every copy, the synchronized one included.
pub(super) fn erase(vault: &dyn SecretVault) -> Result<(), IdentityError> {
    set_pending(vault, None)?;
    vault.delete(DEVICE).map_err(|_| IdentityError::Storage)?;
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        vault.delete(SYNCED).map_err(|_| IdentityError::Storage)?;
    }
    Ok(())
}
