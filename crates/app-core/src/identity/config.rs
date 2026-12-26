//! What a build pins: the identity service's Google clients and the public
//! keys whose certificates it accepts. The build scripts supply them from
//! `config/anonymous-identity.yaml`; a build without them has no identity.
use app_infra::oauth::code_exchange::OAuthClient;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use blind_rsa_signatures::PublicKeySha384PSSRandomized;

pub(crate) const IDENTITY_HOST: &str = "id.isctcomp.app";
pub(crate) const REVIEWS_HOST: &str = "reviews.isctcomp.app";

/// Every key that ever signed pens, as `id:SPKI-in-base64url` separated by
/// commas; the last one signs new pens. The SPKI names the key
/// `rsaEncryption`, as WebCrypto and OpenSSL export it.
const SIGNING_KEYS: Option<&str> = option_env!("ISCT_IDENTITY_SIGNING_KEYS");

pub(crate) fn signing_keys() -> Vec<(u8, PublicKeySha384PSSRandomized)> {
    SIGNING_KEYS
        .unwrap_or_default()
        .split(',')
        .filter_map(|entry| {
            let (id, spki) = entry.trim().split_once(':')?;
            let spki = URL_SAFE_NO_PAD.decode(spki).ok()?;
            Some((id.parse().ok()?, PublicKeySha384PSSRandomized::from_der(&spki).ok()?))
        })
        .collect()
}

/// The identity project's Google client this platform signs in with. Never
/// the one cloud sync or past exams use (`identity` docs, section 3).
#[cfg(target_os = "ios")]
pub(crate) fn google_client() -> Option<OAuthClient> {
    let id = option_env!("ISCT_IDENTITY_GOOGLE_IOS_CLIENT_ID").filter(|id| !id.is_empty())?;
    Some(OAuthClient { id: id.into(), secret: None })
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn google_client() -> Option<OAuthClient> {
    let id = option_env!("ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_ID").filter(|id| !id.is_empty())?;
    Some(OAuthClient {
        id: id.into(),
        secret: option_env!("ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_SECRET").map(str::to_owned),
    })
}
