//! The fixed specification of the anonymous identity: the secret, the keys
//! derived from it, the recovery phrase, the certificate and the signature on
//! each request. None of it may change once a pen exists, or no existing
//! secret finds its pen again.
use super::IdentityError;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use blind_rsa_signatures::{
    BlindMessage, BlindSignature, BlindingResult, DefaultRng, MessageRandomizer,
    PublicKeySha384PSSRandomized, Secret, Signature,
};
use ring::{
    hkdf,
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use sha2::{Digest, Sha256};

pub(super) const SECRET_BYTES: usize = 16;
const CERTIFICATE_VERSION: u8 = 1;
const PREFIX_BYTES: usize = 32;
pub(super) const SIGNATURE_BYTES: usize = 256;

/// 16 random bytes: the identity itself.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct IdentitySecret(pub(super) [u8; SECRET_BYTES]);

impl IdentitySecret {
    pub(super) fn generate() -> Result<Self, IdentityError> {
        let mut bytes = [0; SECRET_BYTES];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| IdentityError::Storage)?;
        Ok(Self(bytes))
    }

    /// The 12 words of BIP-39's English list that encode the secret, with
    /// their checksum.
    pub(super) fn phrase(&self) -> Result<String, IdentityError> {
        Ok(bip39::Mnemonic::from_entropy(&self.0)
            .map_err(|_| IdentityError::Storage)?
            .words()
            .collect::<Vec<_>>()
            .join(" "))
    }

    /// Words in any case, spacing or line breaks.
    pub(super) fn from_phrase(words: &str) -> Result<Self, IdentityError> {
        let words = words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let mnemonic = bip39::Mnemonic::parse_in(bip39::Language::English, words)
            .map_err(|_| IdentityError::Phrase)?;
        let bytes: [u8; SECRET_BYTES] = mnemonic
            .to_entropy()
            .try_into()
            .map_err(|_| IdentityError::Phrase)?;
        Ok(Self(bytes))
    }

    pub(super) fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    pub(super) fn decode(text: &str) -> Result<Self, IdentityError> {
        URL_SAFE_NO_PAD
            .decode(text)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .map(Self)
            .ok_or(IdentityError::Storage)
    }

    /// HKDF-SHA256 over the secret with an empty salt.
    fn derive(&self, info: &[u8]) -> Result<[u8; 32], IdentityError> {
        struct Length;
        impl hkdf::KeyType for Length {
            fn len(&self) -> usize {
                32
            }
        }
        let mut seed = [0; 32];
        hkdf::Salt::new(hkdf::HKDF_SHA256, &[])
            .extract(&self.0)
            .expand(&[info], Length)
            .and_then(|okm| okm.fill(&mut seed))
            .map_err(|_| IdentityError::Storage)?;
        Ok(seed)
    }

    /// The pen: an Ed25519 key pair whose public half is the pen.
    pub(crate) fn pen(&self) -> Result<SigningKey, IdentityError> {
        SigningKey::from_seed(&self.derive(b"isctcomp/pen/v1")?)
    }

    /// The key that may delete the account's row at the identity service.
    /// Nothing tells it and the pen apart as one person's without the secret.
    pub(super) fn manager(&self) -> Result<SigningKey, IdentityError> {
        SigningKey::from_seed(&self.derive(b"isctcomp/manage/v1")?)
    }

    /// The key this device's waiting reviews are sealed with.
    pub(crate) fn local_key(&self) -> Result<[u8; 32], IdentityError> {
        self.derive(b"isctcomp/local/v1")
    }
}

pub(crate) struct SigningKey(Ed25519KeyPair);

impl SigningKey {
    fn from_seed(seed: &[u8; 32]) -> Result<Self, IdentityError> {
        Ed25519KeyPair::from_seed_unchecked(seed)
            .map(Self)
            .map_err(|_| IdentityError::Storage)
    }

    pub(crate) fn public(&self) -> [u8; 32] {
        let mut key = [0; 32];
        key.copy_from_slice(self.0.public_key().as_ref());
        key
    }

    /// The headers that sign a request to `service`: this key, the time, and
    /// a signature over the service, method, path, time and the body's hash.
    pub(crate) fn sign_request(
        &self,
        service: &str,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> [(&'static str, String); 3] {
        let at = app_infra::clock::now().timestamp().to_string();
        let mut message = format!("{service}\n{method}\n{path}\n{at}\n").into_bytes();
        message.extend_from_slice(&Sha256::digest(body));
        [
            ("x-key", URL_SAFE_NO_PAD.encode(self.public())),
            ("x-at", at),
            ("x-signature", URL_SAFE_NO_PAD.encode(self.0.sign(&message).as_ref())),
        ]
    }
}

/// What the app keeps between asking for a signature and receiving it: the
/// blinded pen and how to remove the blinding.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(super) struct Blinding {
    blinded: String,
    secret: String,
    prefix: String,
}

impl Blinding {
    pub(super) fn new(
        key: &PublicKeySha384PSSRandomized,
        pen: &[u8; 32],
    ) -> Result<Self, IdentityError> {
        let result = key
            .blind(&mut DefaultRng, pen)
            .map_err(|_| IdentityError::Response)?;
        let prefix = result.msg_randomizer.ok_or(IdentityError::Response)?;
        Ok(Self {
            blinded: URL_SAFE_NO_PAD.encode(&result.blind_message.0),
            secret: URL_SAFE_NO_PAD.encode(&result.secret.0),
            prefix: URL_SAFE_NO_PAD.encode(prefix.0),
        })
    }

    pub(super) fn blinded(&self) -> &str {
        &self.blinded
    }

    pub(super) fn blinded_bytes(&self) -> Result<Vec<u8>, IdentityError> {
        URL_SAFE_NO_PAD
            .decode(&self.blinded)
            .map_err(|_| IdentityError::Storage)
    }

    /// The certificate from the service's blind signature, checked against
    /// the key this build pins.
    pub(super) fn certificate(
        &self,
        key_id: u8,
        key: &PublicKeySha384PSSRandomized,
        pen: &[u8; 32],
        blind_signature: &[u8],
    ) -> Result<Certificate, IdentityError> {
        let decode = |text: &str| {
            URL_SAFE_NO_PAD
                .decode(text)
                .map_err(|_| IdentityError::Storage)
        };
        let prefix: [u8; PREFIX_BYTES] = decode(&self.prefix)?
            .try_into()
            .map_err(|_| IdentityError::Storage)?;
        let result = BlindingResult {
            blind_message: BlindMessage(decode(&self.blinded)?),
            secret: Secret(decode(&self.secret)?),
            msg_randomizer: Some(MessageRandomizer(prefix)),
        };
        let signature = key
            .finalize(&BlindSignature(blind_signature.to_vec()), &result, pen)
            .map_err(|_| IdentityError::Response)?;
        let mut bytes = vec![CERTIFICATE_VERSION, key_id];
        bytes.extend_from_slice(&prefix);
        bytes.extend_from_slice(&signature.0);
        Ok(Certificate(bytes))
    }
}

/// Version ‖ key id ‖ RFC 9474 prefix ‖ signature over the pen.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Certificate(Vec<u8>);

impl Certificate {
    pub(super) fn decode(text: &str) -> Result<Self, IdentityError> {
        URL_SAFE_NO_PAD
            .decode(text)
            .map(Self)
            .map_err(|_| IdentityError::Storage)
    }

    pub(crate) fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(&self.0)
    }

    pub(super) fn key_id(&self) -> Option<u8> {
        self.0.get(1).copied()
    }

    /// Whether `key` signed this pen.
    pub(super) fn certifies(&self, key: &PublicKeySha384PSSRandomized, pen: &[u8; 32]) -> bool {
        let (Some(&CERTIFICATE_VERSION), Some(prefix), Some(signature)) =
            (self.0.first(), self.0.get(2..2 + PREFIX_BYTES), self.0.get(2 + PREFIX_BYTES..))
        else {
            return false;
        };
        let Ok(prefix) = <[u8; PREFIX_BYTES]>::try_from(prefix) else {
            return false;
        };
        signature.len() == SIGNATURE_BYTES
            && key
                .verify(&Signature(signature.to_vec()), Some(MessageRandomizer(prefix)), pen)
                .is_ok()
    }
}

/// What a sign-in is for. The Google sign-in carries a nonce over the label,
/// the blinded pen and the manage key, so its token can sign only that pen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Purpose {
    Enrol,
    Replace,
}

impl Purpose {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Enrol => "/v1/enrol",
            Self::Replace => "/v1/replace",
        }
    }

    pub(super) fn nonce(self, blinded: &[u8], manage_key: &[u8; 32]) -> String {
        let label: &[u8] = match self {
            Self::Enrol => b"isctcomp/enrol/v2",
            Self::Replace => b"isctcomp/replace/v2",
        };
        let mut hash = Sha256::new();
        hash.update(label);
        hash.update(Sha256::digest(blinded));
        hash.update(manage_key);
        URL_SAFE_NO_PAD.encode(hash.finalize())
    }
}
