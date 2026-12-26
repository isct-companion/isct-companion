//! The anonymous identity: a secret on the person's devices, the pen derived
//! from it, and the identity service's blind certificate that the pen belongs
//! to some school account (RFC 9474). The service never sees the pen, so no
//! one can tell from its records whose pen it is.
//!
//! The review service learns the pen from its certificate the first time the
//! app talks to it (`course_reviews`), over a client of its own.
mod config;
pub(crate) mod http;
pub(crate) mod keys;
mod model;
pub(crate) mod stored;

pub use model::*;

use app_infra::{
    oauth::{
        self,
        code_exchange::{CodeExchange, OAuthClient, Options},
        NativeBrowserAuth, OAuthError,
    },
    vault::SecretVault,
};
use app_rules::{
    error::{Coded, ErrorCode},
    workspace::dates::japan_today,
};
use blind_rsa_signatures::PublicKeySha384PSSRandomized;
use http::ServiceClient;
use keys::{Blinding, Certificate, IdentitySecret, Purpose};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use stored::{Device, Identity, Pending};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("This build has no anonymous identity service")]
    Unavailable,
    #[error("The identity request failed at the transport layer")]
    Network,
    #[error("The identity request timed out")]
    Timeout,
    #[error("The identity service answered something unexpected")]
    Response,
    #[error("The identity could not be read or saved on this device")]
    Storage,
    #[error("The sign-in was cancelled")]
    Cancelled,
    #[error("Google did not confirm the school account")]
    SignIn,
    #[error("The account is not a school Google account")]
    NotSchool,
    #[error("This school account already has an identity")]
    Enrolled,
    #[error("This school account replaced its identity less than a year ago")]
    ReplacedRecently,
    #[error("This school account has no identity")]
    NotEnrolled,
    #[error("The recovery phrase is not 12 valid words")]
    Phrase,
    #[error("The review service does not know this identity")]
    NotRegistered,
    #[error("The certificate is not one this app accepts")]
    Certificate,
    #[error("The device clock is off by more than five minutes")]
    Clock,
    #[error("An identity is already on this device")]
    Present,
}

impl Coded for IdentityError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Unavailable | Self::Response => ErrorCode::Unavailable,
            Self::Network => ErrorCode::Network,
            Self::Timeout => ErrorCode::Timeout,
            Self::Storage => ErrorCode::Storage,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::SignIn => ErrorCode::IdentitySignIn,
            Self::NotSchool => ErrorCode::IdentityNotSchool,
            Self::Enrolled => ErrorCode::IdentityEnrolled,
            Self::ReplacedRecently => ErrorCode::IdentityReplacedRecently,
            Self::NotEnrolled | Self::NotRegistered => ErrorCode::IdentityNotEnrolled,
            Self::Phrase => ErrorCode::IdentityPhrase,
            Self::Certificate => ErrorCode::IdentityCertificate,
            Self::Clock => ErrorCode::IdentityClock,
            Self::Present => ErrorCode::IdentityPresent,
        }
    }
}

impl From<OAuthError> for IdentityError {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Cancelled => Self::Cancelled,
            OAuthError::Timeout => Self::Timeout,
            OAuthError::Configuration => Self::Unavailable,
            _ => Self::SignIn,
        }
    }
}

const IDENTITY_LABEL: &str = "isctcomp/identity/v1";
pub(crate) const REVIEWS_LABEL: &str = "isctcomp/reviews/v1";

/// What a shell lends the identity: the browser that shows Google's page.
pub struct IdentitySignIn {
    pub browser: Arc<dyn NativeBrowserAuth>,
}

pub struct IdentityService {
    vault: Arc<dyn SecretVault>,
    identity: ServiceClient,
    reviews: Arc<ServiceClient>,
    google: Option<(OAuthClient, Arc<dyn NativeBrowserAuth>)>,
    keys: Vec<(u8, PublicKeySha384PSSRandomized)>,
    /// One change at a time.
    gate: Mutex<()>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claimed {
    signature: Option<String>,
    key_id: Option<u8>,
    available_from: Option<String>,
}

impl IdentityService {
    pub(crate) fn new(
        vault: Arc<dyn SecretVault>,
        sign_in: Option<IdentitySignIn>,
    ) -> Result<Self, IdentityError> {
        Ok(Self {
            vault,
            identity: ServiceClient::new(config::IDENTITY_HOST, IDENTITY_LABEL)?,
            reviews: Arc::new(ServiceClient::new(config::REVIEWS_HOST, REVIEWS_LABEL)?),
            google: config::google_client().zip(sign_in.map(|sign_in| sign_in.browser)),
            keys: config::signing_keys(),
            gate: Mutex::new(()),
        })
    }

    /// The review service's client; `course_reviews` sends everything there.
    pub(crate) fn reviews(&self) -> Arc<ServiceClient> {
        self.reviews.clone()
    }

    fn configured(&self) -> bool {
        self.google.is_some() && !self.keys.is_empty()
    }

    fn key(&self, id: u8) -> Option<&PublicKeySha384PSSRandomized> {
        self.keys
            .iter()
            .find(|(key_id, _)| *key_id == id)
            .map(|(_, key)| key)
    }

    fn current_key(&self) -> Result<(u8, &PublicKeySha384PSSRandomized), IdentityError> {
        self.keys
            .last()
            .map(|(id, key)| (*id, key))
            .ok_or(IdentityError::Unavailable)
    }

    /// `cancel` ends a sign-in the person closed or the session ended.
    pub(crate) async fn act(
        &self,
        action: IdentityAction,
        cancel: CancellationToken,
    ) -> Result<IdentityAnswer, IdentityError> {
        if !self.configured() {
            return Ok(IdentityAnswer::Status {
                status: IdentityStatus::Unavailable,
            });
        }
        let _gate = self.gate.lock().await;
        match action {
            IdentityAction::Status => self.collect_if_due().await?,
            IdentityAction::Enrol => self.enrol(&cancel).await?,
            IdentityAction::Replace => self.replace(&cancel).await?,
            IdentityAction::UseSynced => self.use_synced()?,
            IdentityAction::Restore { phrase } => self.restore(&phrase).await?,
            IdentityAction::Delete { keep_reviews } => {
                return self
                    .delete(keep_reviews)
                    .await
                    .map(|from| IdentityAnswer::Deleted { from })
            }
        }
        Ok(IdentityAnswer::Status { status: self.status()? })
    }

    fn status(&self) -> Result<IdentityStatus, IdentityError> {
        let vault = self.vault.as_ref();
        Ok(match stored::device(vault)? {
            Device::Unused => IdentityStatus::None { synced: true },
            Device::Empty => IdentityStatus::None {
                synced: stored::synced(vault)?.is_some(),
            },
            Device::Held(identity) if identity.certificate.is_some() => {
                IdentityStatus::Ready { registered: identity.registered }
            }
            Device::Held(_) => match stored::pending(vault)? {
                Some(Pending { from: Some(from), .. }) => IdentityStatus::Waiting { from },
                _ => IdentityStatus::Enrolling,
            },
        })
    }

    /// The certified identity, for the review service.
    pub(crate) fn held(&self) -> Result<Identity, IdentityError> {
        match stored::device(self.vault.as_ref())? {
            Device::Held(identity) if identity.certificate.is_some() => Ok(identity),
            _ => Err(IdentityError::NotEnrolled),
        }
    }

    /// The review service now knows the pen.
    pub(crate) fn mark_registered(&self, mut identity: Identity) -> Result<(), IdentityError> {
        identity.registered = true;
        stored::save(self.vault.as_ref(), &identity)
    }

    /// The 12 words, once the review service knows the pen: before that, the
    /// words alone could not bring the certificate back.
    pub(crate) fn phrase(&self) -> Result<String, IdentityError> {
        let identity = self.held()?;
        if !identity.registered {
            return Err(IdentityError::NotRegistered);
        }
        identity.secret.phrase()
    }

    /// [`Self::phrase`] as an SVG QR code.
    pub(crate) fn phrase_qr(&self) -> Result<String, IdentityError> {
        let code = qrcode::QrCode::new(self.phrase()?).map_err(|_| IdentityError::Storage)?;
        Ok(code
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .build())
    }

    /// The device's secret for a new sign-in: the one already waiting, or a
    /// new one. A device with a certified identity never starts another.
    fn secret_for(&self, purpose: Purpose) -> Result<(Identity, Pending), IdentityError> {
        let vault = self.vault.as_ref();
        let (_, key) = self.current_key()?;
        match (stored::device(vault)?, stored::pending(vault)?) {
            (Device::Held(identity), _) if identity.certificate.is_some() => {
                Err(IdentityError::Present)
            }
            (Device::Held(identity), Some(pending)) if pending.purpose == purpose => {
                Ok((identity, pending))
            }
            (Device::Held(_), Some(_)) => Err(IdentityError::Present),
            (Device::Unused, _) if purpose == Purpose::Replace => Err(IdentityError::Present),
            (device, _) => {
                if purpose == Purpose::Replace && stored::synced(vault)?.is_some() {
                    return Err(IdentityError::Present);
                }
                let identity = match device {
                    Device::Held(identity) => identity,
                    _ => Identity {
                        secret: IdentitySecret::generate()?,
                        certificate: None,
                        registered: false,
                    },
                };
                let pending = Pending {
                    purpose,
                    blinding: Blinding::new(key, &identity.secret.pen()?.public())?,
                    from: None,
                };
                // The secret is saved before the blinding, so a pending
                // signature never outlives the secret it is for.
                stored::save(vault, &identity)?;
                stored::set_pending(vault, Some(&pending))?;
                Ok((identity, pending))
            }
        }
    }

    async fn enrol(&self, cancel: &CancellationToken) -> Result<(), IdentityError> {
        let vault = self.vault.as_ref();
        // The account's identity is already in iCloud Keychain: another
        // sign-in could only be told so.
        if !matches!(stored::device(vault)?, Device::Held(_)) && stored::synced(vault)?.is_some() {
            return self.use_synced();
        }
        let (identity, pending) = self.secret_for(Purpose::Enrol)?;
        let claimed = self.claim(&identity, &pending, cancel).await;
        if matches!(claimed, Err(IdentityError::Enrolled)) {
            // The account has another identity: this device's secret has no
            // future. A synchronized copy may be that identity, and stays.
            stored::forget_on_device(vault)?;
        }
        self.finish(identity, pending, claimed?)
    }

    async fn replace(&self, cancel: &CancellationToken) -> Result<(), IdentityError> {
        let (identity, pending) = self.secret_for(Purpose::Replace)?;
        let claimed = self.claim(&identity, &pending, cancel).await?;
        self.finish(identity, pending, claimed)
    }

    /// Signs in to Google for this blinded pen and sends the token. The token
    /// goes to the identity service and nowhere else, and is not kept.
    async fn claim(
        &self,
        identity: &Identity,
        pending: &Pending,
        cancel: &CancellationToken,
    ) -> Result<Claimed, IdentityError> {
        let (client, browser) = self.google.as_ref().ok_or(IdentityError::Unavailable)?;
        let manage_key = identity.secret.manager()?.public();
        let nonce = pending
            .purpose
            .nonce(&pending.blinding.blinded_bytes()?, &manage_key);
        let options = Options {
            scope: "openid email",
            prompt: "select_account",
            offline: false,
            hosted_domain: Some("m.isct.ac.jp"),
            nonce: Some(&nonce),
        };
        #[cfg(target_os = "ios")]
        let (authorization, callback) =
            oauth::authorize(client, options, browser.as_ref(), cancel).await?;
        #[cfg(not(target_os = "ios"))]
        let (authorization, callback) =
            oauth::authorize(&client.id, 0, options, browser.as_ref(), cancel).await?;
        let token = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(IdentityError::Cancelled),
            tokens = async { CodeExchange::new()?.exchange(client, &authorization, &callback).await } => tokens?,
        }
        .id_token
        .ok_or(IdentityError::SignIn)?;
        let body = json!({
            "token": token,
            "blinded": pending.blinding.blinded(),
            "manageKey": base64_url(&manage_key),
        });
        Ok(self
            .identity
            .send(Method::POST, pending.purpose.path(), Some(&body), &[])
            .await?)
    }

    fn finish(
        &self,
        mut identity: Identity,
        mut pending: Pending,
        claimed: Claimed,
    ) -> Result<(), IdentityError> {
        let vault = self.vault.as_ref();
        if let Some(from) = claimed.available_from {
            pending.from = Some(from);
            return stored::set_pending(vault, Some(&pending));
        }
        let (Some(signature), Some(key_id)) = (claimed.signature, claimed.key_id) else {
            return Err(IdentityError::Response);
        };
        let key = self.key(key_id).ok_or(IdentityError::Certificate)?;
        let signature = keys_decode(&signature)?;
        let certificate = pending.blinding.certificate(
            key_id,
            key,
            &identity.secret.pen()?.public(),
            &signature,
        )?;
        identity.certificate = Some(certificate);
        stored::save(vault, &identity)?;
        stored::set_pending(vault, None)
    }

    /// A replacement whose day has come is signed without another sign-in:
    /// the manage key it was asked with signs the request.
    async fn collect_if_due(&self) -> Result<(), IdentityError> {
        let vault = self.vault.as_ref();
        let (Device::Held(identity), Some(pending)) =
            (stored::device(vault)?, stored::pending(vault)?)
        else {
            return Ok(());
        };
        let Some(from) = pending.from.clone() else {
            return Ok(());
        };
        let today = japan_today(app_infra::clock::now()).to_string();
        if today < from {
            return Ok(());
        }
        let body = json!({ "blinded": pending.blinding.blinded() });
        let claimed = match self
            .identity
            .signed(&identity.secret.manager()?, Method::POST, "/v1/collect", Some(&body))
            .await
        {
            Ok(claimed) => claimed,
            // Offline: the status stays Waiting and the next look tries again.
            Err(http::Failure::Transport(_)) => return Ok(()),
            Err(refused) => return Err(refused.into()),
        };
        self.finish(identity, pending, claimed)
    }

    fn use_synced(&self) -> Result<(), IdentityError> {
        let vault = self.vault.as_ref();
        let synced = stored::synced(vault)?.ok_or(IdentityError::NotEnrolled)?;
        stored::save(vault, &synced)
    }

    /// The identity from its 12 words: the review service gives back the
    /// pen's certificate, which this build checks itself.
    async fn restore(&self, phrase: &str) -> Result<(), IdentityError> {
        let secret = IdentitySecret::from_phrase(phrase)?;
        if matches!(stored::device(self.vault.as_ref())?, Device::Held(held) if held.certificate.is_some() && held.secret != secret)
        {
            return Err(IdentityError::Present);
        }
        let pen = secret.pen()?;
        #[derive(Deserialize)]
        struct Answer {
            certificate: String,
        }
        let answer: Answer = self
            .reviews
            .signed(&pen, Method::GET, "/v1/pen", None)
            .await?;
        let certificate = Certificate::decode(&answer.certificate)?;
        let key = certificate
            .key_id()
            .and_then(|id| self.key(id))
            .ok_or(IdentityError::Certificate)?;
        if !certificate.certifies(key, &pen.public()) {
            return Err(IdentityError::Certificate);
        }
        stored::set_pending(self.vault.as_ref(), None)?;
        stored::save(
            self.vault.as_ref(),
            &Identity {
                secret,
                certificate: Some(certificate),
                registered: true,
            },
        )
    }

    /// Reviews first, while the pen still signs; then the account's row;
    /// then every copy here. A step that fails leaves the later ones undone,
    /// so the person can try again.
    async fn delete(&self, keep_reviews: bool) -> Result<String, IdentityError> {
        let identity = match stored::device(self.vault.as_ref())? {
            Device::Held(identity) => identity,
            _ => return Err(IdentityError::NotEnrolled),
        };
        // Another device may have registered the pen, so only the service
        // knows. One it does not know, or closed on an earlier try, is done.
        if identity.certificate.is_some() {
            let body = json!({ "keepReviews": keep_reviews });
            let closed = self
                .reviews
                .signed::<serde_json::Value>(
                    &identity.secret.pen()?,
                    Method::POST,
                    "/v1/close",
                    Some(&body),
                )
                .await;
            match closed {
                Ok(_) => {}
                Err(http::Failure::Refused { code, .. }) if code == "not-registered" => {}
                Err(failure) => return Err(failure.into()),
            }
        }
        #[derive(Deserialize)]
        struct Left {
            from: String,
        }
        let from = match self
            .identity
            .signed::<Left>(
                &identity.secret.manager()?,
                Method::POST,
                "/v1/leave",
                Some(&json!({})),
            )
            .await
        {
            Ok(left) => left.from,
            // A sign-in that never finished left no row.
            Err(http::Failure::Refused { code, .. })
                if code == "not-enrolled" && identity.certificate.is_none() =>
            {
                String::new()
            }
            Err(failure) => return Err(failure.into()),
        };
        stored::erase(self.vault.as_ref())?;
        Ok(from)
    }

    /// A full reset of this device (`reset.rs`).
    pub(crate) fn forget_on_device(&self) -> Result<(), IdentityError> {
        stored::forget_on_device(self.vault.as_ref())
    }
}

fn base64_url(bytes: &[u8]) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    URL_SAFE_NO_PAD.encode(bytes)
}

fn keys_decode(text: &str) -> Result<Vec<u8>, IdentityError> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| IdentityError::Response)
}

#[cfg(test)]
#[path = "../tests/identity.rs"]
mod tests;

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        IdentityStatus::decl(cfg),
        IdentityAction::decl(cfg),
        IdentityAnswer::decl(cfg),
    ]
}
