//! The anonymous identity: a secret only the person holds, the pen derived
//! from it, and the identity service's blind certificate that the pen belongs
//! to some school account (RFC 9474). The service never sees the pen, so no
//! one can tell from its records whose pen it is.
//!
//! The review service learns the pen from its certificate the first time the
//! app talks to it (`course_reviews`), over a client of its own.
//!
//! The secret reaches the person's other devices through their own private
//! files at the LMS (`stored`), and nothing else brings it back.
mod config;
pub(crate) mod http;
pub(crate) mod keys;
mod model;
mod stored;

pub use model::*;
pub(crate) use stored::COPY_NAME;

use crate::saved_secrets::OwnerCheckError;
use app_infra::{
    lock::Guarded,
    oauth::{
        self,
        code_exchange::{OAuthClient, Options},
        NativeBrowserAuth, OAuthError, OpenSignIn,
    },
    vault::SecretVault,
};
use app_rules::error::{named, Coded, ErrorCode};
use app_school::moodle::{submission::TransportError, PrivateFile};
use blind_rsa_signatures::PublicKeySha384PSSRandomized;
use http::ServiceClient;
use keys::{Blinding, Certificate, IdentitySecret, Purpose};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, Instant},
};
use stored::{Identity, LmsCopy, Proof};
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
    /// `code` names the account's row to the developers.
    #[error("This school account has replaced its identity before")]
    ReplacedBefore { code: String },
    #[error("This school account deleted its identity for good")]
    AccountClosed { code: String },
    #[error("This school account has no identity")]
    NotEnrolled,
    #[error("This identity was deleted")]
    Closed,
    #[error("The LMS did not take or give the identity's copy: {0}")]
    Lms(#[from] TransportError),
    #[error("The review service does not know this identity")]
    NotRegistered,
    #[error("The certificate is not one this app accepts")]
    Certificate,
    #[error("The device clock is off by more than five minutes")]
    Clock,
    #[error(transparent)]
    OwnerCheck(#[from] OwnerCheckError),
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
            Self::ReplacedBefore { .. } => ErrorCode::IdentityReplacedBefore,
            Self::AccountClosed { .. } => ErrorCode::IdentityAccountClosed,
            Self::NotEnrolled | Self::NotRegistered | Self::Closed => {
                ErrorCode::IdentityNotEnrolled
            }
            Self::Lms(TransportError::Rejected(_)) => ErrorCode::IdentityLms,
            Self::Lms(error) => error.code(),
            Self::Certificate => ErrorCode::IdentityCertificate,
            Self::Clock => ErrorCode::IdentityClock,
            Self::OwnerCheck(error) => error.code(),
        }
    }

    fn params(&self) -> HashMap<String, String> {
        match self {
            Self::ReplacedBefore { code } | Self::AccountClosed { code } => {
                named([("code", code.clone())])
            }
            _ => HashMap::new(),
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

/// How long an automatic look at the LMS copy counts.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);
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
    copy: PrivateFile,
    /// One change at a time. A sign-in lets go of it while the person is in
    /// the browser.
    gate: Mutex<()>,
    open: OpenSignIn,
    /// When the LMS copy was last looked for.
    looked: StdMutex<Option<Instant>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claimed {
    signature: String,
    key_id: u8,
}

/// The certified identity, for the review service.
pub(crate) struct Held {
    pub(crate) secret: IdentitySecret,
    pub(crate) certificate: Certificate,
    pub(crate) registered: bool,
}

impl IdentityService {
    pub(crate) fn new(
        vault: Arc<dyn SecretVault>,
        sign_in: Option<IdentitySignIn>,
        copy: PrivateFile,
    ) -> Result<Self, IdentityError> {
        Ok(Self {
            vault,
            identity: ServiceClient::new(config::IDENTITY_HOST, IDENTITY_LABEL)?,
            reviews: Arc::new(ServiceClient::new(config::REVIEWS_HOST, REVIEWS_LABEL)?),
            google: config::google_client().zip(sign_in.map(|sign_in| sign_in.browser)),
            keys: config::signing_keys(),
            copy,
            gate: Mutex::new(()),
            open: OpenSignIn::default(),
            looked: StdMutex::default(),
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
        match action {
            IdentityAction::Status => {
                let _gate = self.gate.lock().await;
                self.look().await?;
            }
            IdentityAction::Enrol => self.sign_up(Purpose::Enrol, &cancel).await?,
            IdentityAction::Replace => self.sign_up(Purpose::Replace, &cancel).await?,
            IdentityAction::CancelSignIn => self.open.cancel(),
            IdentityAction::Delete => {
                let _gate = self.gate.lock().await;
                return self.delete().await;
            }
        }
        Ok(IdentityAnswer::Status { status: self.status()? })
    }

    fn status(&self) -> Result<IdentityStatus, IdentityError> {
        Ok(match self.load()?.map(|identity| identity.proof) {
            None => IdentityStatus::None,
            Some(Proof::Waiting(_)) => IdentityStatus::Enrolling,
            Some(Proof::Certified { .. }) => IdentityStatus::Ready,
        })
    }

    fn load(&self) -> Result<Option<Identity>, IdentityError> {
        stored::load(self.vault.as_ref())
    }

    fn save(&self, identity: &Identity) -> Result<(), IdentityError> {
        stored::save(self.vault.as_ref(), identity)
    }

    /// The certified identity with its certificate, and whether the review
    /// service knows the pen.
    pub(crate) fn held(&self) -> Result<Held, IdentityError> {
        match self.load()? {
            Some(Identity {
                secret,
                proof: Proof::Certified { certificate, registered },
                ..
            }) => Ok(Held { secret, certificate, registered }),
            _ => Err(IdentityError::NotEnrolled),
        }
    }

    /// Whether this device has no identity. A vault that does not answer does
    /// not say so.
    pub(crate) fn gone(&self) -> bool {
        matches!(self.load(), Ok(None))
    }

    /// The certified identity, with its pen known to the review service. One
    /// deleted on another device goes here too.
    pub(crate) async fn registered(&self) -> Result<Held, IdentityError> {
        let identity = self.held()?;
        match self.register(&identity).await {
            Ok(()) => Ok(identity),
            Err(IdentityError::Closed) => {
                self.let_go_closed(&identity.secret).await?;
                Err(IdentityError::NotEnrolled)
            }
            Err(error) => Err(error),
        }
    }

    async fn register(&self, identity: &Held) -> Result<(), IdentityError> {
        if identity.registered {
            return Ok(());
        }
        let pen = identity.secret.pen()?;
        let body = json!({ "certificate": identity.certificate.encode() });
        self.reviews
            .signed::<serde_json::Value>(&pen, Method::POST, "/v1/pen", Some(&body))
            .await?;
        self.mark_registered()
    }

    fn mark_registered(&self) -> Result<(), IdentityError> {
        let Some(mut identity) = self.load()? else {
            return Ok(());
        };
        if let Proof::Certified { registered, .. } = &mut identity.proof {
            *registered = true;
        }
        self.save(&identity)
    }

    /// Brings an identity of the person's other devices here, or puts the LMS
    /// copy back where it is gone. A look that fails changes nothing; the
    /// next one tries again.
    async fn look(&self) -> Result<(), IdentityError> {
        let now = Instant::now();
        let counts = |at: &Instant| now.duration_since(*at) < LOOK_AGAIN;
        if self.looked.guard().as_ref().is_some_and(counts) {
            return Ok(());
        }
        let looked = match self.load()? {
            Some(identity) if matches!(identity.proof, Proof::Certified { .. }) => {
                self.keep_copy(identity).await
            }
            // Another device of the person may have finished the sign-in.
            _ => self.adopt().await.map(drop),
        };
        match looked {
            Ok(()) => *self.looked.guard() = Some(now),
            Err(error) => log::info!("[identity] the LMS copy: {error}"),
        }
        Ok(())
    }

    /// Whether this device has an identity, after a look for one at the LMS.
    pub(crate) async fn found(&self) -> bool {
        if !self.configured() {
            return false;
        }
        let _gate = self.gate.lock().await;
        self.look().await.is_ok() && self.held().is_ok()
    }

    /// The LMS copy as this device's identity, if there is one that was not
    /// deleted. The file of one that was goes.
    async fn adopt(&self) -> Result<Option<Identity>, IdentityError> {
        let found = self.copy.read().await?;
        let Some(copy) = found.contents.as_deref().and_then(LmsCopy::read) else {
            return Ok(None);
        };
        let proof = match self.certificate_of(&copy.secret).await {
            Ok(certificate) => Proof::Certified { certificate, registered: true },
            Err(IdentityError::Closed) => {
                self.let_go_closed(&copy.secret).await?;
                return Ok(None);
            }
            Err(IdentityError::NotRegistered) => match copy.blinding {
                Some(blinding) => Proof::Waiting(blinding),
                None => return Ok(None),
            },
            Err(error) => return Err(error),
        };
        let identity = Identity {
            secret: copy.secret,
            lms_user: found.user,
            proof,
        };
        self.save(&identity)?;
        Ok(Some(identity))
    }

    /// Writes the copy again where it is gone, unless the identity was deleted
    /// on another device: then it goes here too, whatever the LMS holds.
    async fn keep_copy(&self, identity: Identity) -> Result<(), IdentityError> {
        // Until the review service knows the pen, a copy could not bring the
        // certificate back.
        if !matches!(identity.proof, Proof::Certified { registered: true, .. }) {
            return Ok(());
        }
        match self.certificate_of(&identity.secret).await {
            Ok(_) => {}
            Err(IdentityError::Closed) => return self.let_go_closed(&identity.secret).await,
            Err(error) => return Err(error),
        }
        let found = self.copy.read().await?;
        if found.user == identity.lms_user && found.contents.is_none() {
            self.copy.write(&LmsCopy::of(&identity)?).await?;
        }
        Ok(())
    }

    /// The certificate the review service keeps of a pen, which this build
    /// checks itself.
    async fn certificate_of(&self, secret: &IdentitySecret) -> Result<Certificate, IdentityError> {
        let pen = secret.pen()?;
        #[derive(Deserialize)]
        struct Answer {
            certificate: Certificate,
        }
        let Answer { certificate } = self
            .reviews
            .signed(&pen, Method::GET, "/v1/pen", None)
            .await?;
        let key = certificate
            .key_id()
            .and_then(|id| self.key(id))
            .ok_or(IdentityError::Certificate)?;
        if !certificate.certifies(key, &pen.public()) {
            return Err(IdentityError::Certificate);
        }
        Ok(certificate)
    }

    /// The identity a sign-in is for, kept here and at the LMS before the
    /// certificate is asked for: the one there already, or a new one.
    async fn prepare(&self) -> Result<Identity, IdentityError> {
        let mut identity = match self.load()? {
            Some(identity) if matches!(identity.proof, Proof::Certified { .. }) => identity,
            _ => match self.adopt().await? {
                Some(identity) => identity,
                None => {
                    let secret = IdentitySecret::generate()?;
                    let blinding = self.blinding(&secret)?;
                    self.keep(secret, blinding).await?
                }
            },
        };
        // A blinding for a key since retired can no longer be signed.
        if let Proof::Waiting(blinding) = &identity.proof {
            if blinding.key_id != self.current_key()?.0 {
                let blinding = self.blinding(&identity.secret)?;
                identity = self.keep(identity.secret, blinding).await?;
            }
        }
        Ok(identity)
    }

    fn blinding(&self, secret: &IdentitySecret) -> Result<Blinding, IdentityError> {
        let (key_id, key) = self.current_key()?;
        Blinding::new(key_id, key, &secret.pen()?.public())
    }

    /// Writes the copy and reads it back. Of two devices that start at once,
    /// both go on with the copy that stayed.
    async fn keep(
        &self,
        secret: IdentitySecret,
        blinding: Blinding,
    ) -> Result<Identity, IdentityError> {
        let mut identity = Identity {
            secret,
            lms_user: 0,
            proof: Proof::Waiting(blinding),
        };
        self.copy.write(&LmsCopy::of(&identity)?).await?;
        let found = self.copy.read().await?;
        let copy = found.contents.as_deref().and_then(LmsCopy::read);
        let Some(LmsCopy {
            secret, blinding: Some(blinding), ..
        }) = copy
        else {
            return Err(IdentityError::Response);
        };
        identity.secret = secret;
        identity.lms_user = found.user;
        identity.proof = Proof::Waiting(blinding);
        self.save(&identity)?;
        Ok(identity)
    }

    async fn sign_up(
        &self,
        purpose: Purpose,
        cancel: &CancellationToken,
    ) -> Result<(), IdentityError> {
        self.open
            .run(cancel, |cancel| self.claim(purpose, cancel))
            .await
    }

    /// Certifies this device's pen. An identity found on the way needs no
    /// sign-in.
    async fn claim(
        &self,
        purpose: Purpose,
        cancel: CancellationToken,
    ) -> Result<(), IdentityError> {
        let mut identity = {
            let _gate = self.gate.lock().await;
            self.prepare().await?
        };
        let Proof::Waiting(blinding) = &identity.proof else {
            return Ok(());
        };
        let claimed = self
            .sign_in(&identity.secret, blinding, purpose, &cancel)
            .await;
        let _gate = self.gate.lock().await;
        // The device was reset meanwhile.
        if self.load()?.is_none_or(|now| now.secret != identity.secret) {
            return Err(IdentityError::Cancelled);
        }
        let claimed = match claimed {
            Err(IdentityError::Enrolled) => {
                // The account has another pen, so this one has no future. Its
                // copy makes room for the other's, which may be there by now.
                self.delete_copy(&identity.secret).await?;
                stored::erase(self.vault.as_ref())?;
                let other = self.adopt().await?;
                return other.map(|_| ()).ok_or(IdentityError::Enrolled);
            }
            // Deleted on another device: what is here belongs to that identity.
            Err(error @ IdentityError::AccountClosed { .. }) => {
                self.let_go(&identity.secret).await?;
                return Err(error);
            }
            claimed => claimed?,
        };
        // The service signs a retried claim with the key it first used.
        if claimed.key_id != blinding.key_id {
            return Err(IdentityError::Certificate);
        }
        let key = self.key(claimed.key_id).ok_or(IdentityError::Certificate)?;
        let certificate = blinding.certificate(
            key,
            &identity.secret.pen()?.public(),
            &keys_decode(&claimed.signature)?,
        )?;
        identity.proof = Proof::Certified { certificate, registered: false };
        self.save(&identity)
    }

    /// Signs in to Google for this blinded pen and sends the token. The token
    /// goes to the identity service and nowhere else, and is not kept.
    async fn sign_in(
        &self,
        secret: &IdentitySecret,
        blinding: &Blinding,
        purpose: Purpose,
        cancel: &CancellationToken,
    ) -> Result<Claimed, IdentityError> {
        let (client, browser) = self.google.as_ref().ok_or(IdentityError::Unavailable)?;
        let manage_key = secret.manager()?.public();
        let nonce = purpose.nonce(&blinding.blinded_bytes()?, &manage_key);
        let options = Options {
            scope: "openid email",
            prompt: "select_account",
            offline: false,
            hosted_domain: Some("m.isct.ac.jp"),
            nonce: Some(&nonce),
            #[cfg(not(target_os = "ios"))]
            port: 0,
        };
        let token = oauth::sign_in(client, options, browser.as_ref(), cancel)
            .await?
            .id_token
            .ok_or(IdentityError::SignIn)?;
        let body = json!({
            "token": token,
            "blinded": blinding.blinded(),
            "keyId": blinding.key_id,
            "manageKey": base64_url(&manage_key),
        });
        Ok(self
            .identity
            .send(Method::POST, purpose.path(), Some(&body), &[])
            .await?)
    }

    /// The pen with all it wrote first, then the account's row, then the copy at
    /// the LMS and this device's. Each step may be done again, so after a
    /// failure the person tries again, or whoever next finds the pen closed does
    /// the rest (`let_go_closed`).
    async fn delete(&self) -> Result<IdentityAnswer, IdentityError> {
        let identity = self.held()?;
        // A pen the service never met could still come to it from another
        // device, so it is registered to be closed.
        match self.register(&identity).await {
            Ok(()) | Err(IdentityError::Closed) => {}
            Err(error) => return Err(error),
        }
        let nothing = json!({});
        self.reviews
            .signed::<serde_json::Value>(
                &identity.secret.pen()?,
                Method::POST,
                "/v1/close",
                Some(&nothing),
            )
            .await?;
        self.leave(&identity.secret).await?;
        let copy_left = self.let_go(&identity.secret).await?;
        Ok(IdentityAnswer::Deleted { copy_left })
    }

    /// Closes the account's row.
    async fn leave(&self, secret: &IdentitySecret) -> Result<(), IdentityError> {
        let left = self
            .identity
            .signed::<serde_json::Value>(
                &secret.manager()?,
                Method::POST,
                "/v1/leave",
                Some(&json!({})),
            )
            .await;
        match left.map_err(IdentityError::from) {
            // The account has another pen since, or an operator removed its
            // row: that stays.
            Ok(_) | Err(IdentityError::NotEnrolled) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Lets go of an identity whose pen the review service says is closed: its
    /// owner deleted it, here or on another device. That deletion may have
    /// ended before the account's row was closed, so it is closed first; until
    /// it is, the identity stays for the next try.
    pub(crate) async fn let_go_closed(&self, secret: &IdentitySecret) -> Result<(), IdentityError> {
        self.leave(secret).await?;
        self.let_go(secret).await.map(drop)
    }

    /// Removes a closed identity from the LMS and this device. The LMS failing
    /// holds nothing up, since the file is of no use to anyone; answers whether
    /// it is still there.
    async fn let_go(&self, secret: &IdentitySecret) -> Result<bool, IdentityError> {
        let copy_left = self.delete_copy(secret).await.is_err();
        stored::erase(self.vault.as_ref())?;
        Ok(copy_left)
    }

    async fn delete_copy(&self, secret: &IdentitySecret) -> Result<(), IdentityError> {
        let found = self.copy.read().await?;
        match found.contents.as_deref().and_then(LmsCopy::read) {
            Some(copy) if copy.secret == *secret => Ok(self.copy.delete().await?),
            _ => Ok(()),
        }
    }

    /// A full reset of this device (`reset.rs`); the LMS copy stays. A look
    /// under way ends first, or it would save the identity again.
    pub(crate) async fn forget_on_device(&self) -> Result<(), IdentityError> {
        let _gate = self.gate.lock().await;
        *self.looked.guard() = None;
        stored::erase(self.vault.as_ref())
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
