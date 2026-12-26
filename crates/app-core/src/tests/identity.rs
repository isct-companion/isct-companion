use super::keys::{Blinding, IdentitySecret, Purpose};
use blind_rsa_signatures::{DefaultRng, KeyPairSha384PSSRandomized};

/// A pen certified through the blind protocol verifies under the signer's
/// public key, and only for that pen; the waiting blinding survives being
/// saved, as it does between sign-in and the service's answer.
#[test]
fn blind_certificate_certifies_only_its_pen() {
    let pair = KeyPairSha384PSSRandomized::generate(&mut DefaultRng, 2048).unwrap();
    let secret = IdentitySecret::generate().unwrap();
    let pen = secret.pen().unwrap().public();
    let blinding = Blinding::new(7, &pair.pk, &pen).unwrap();
    let saved: Blinding = serde_json::from_str(&serde_json::to_string(&blinding).unwrap()).unwrap();
    let blind_signature = pair.sk.blind_sign(saved.blinded_bytes().unwrap()).unwrap();
    let certificate = saved
        .certificate(&pair.pk, &pen, &blind_signature.0)
        .unwrap();
    assert_eq!(certificate.encode().len(), 387, "290 bytes in base64url");
    assert_eq!(certificate.key_id(), Some(7));
    assert!(certificate.certifies(&pair.pk, &pen));
    let other = IdentitySecret::generate().unwrap().pen().unwrap().public();
    assert!(!certificate.certifies(&pair.pk, &other));
}

/// The enrol nonce binds the sign-in to one blinded pen and one manage key,
/// and to its purpose.
#[test]
fn nonce_binds_purpose_pen_and_manage_key() {
    let key = [1; 32];
    let enrol = Purpose::Enrol.nonce(b"blinded", &key);
    assert_ne!(enrol, Purpose::Replace.nonce(b"blinded", &key));
    assert_ne!(enrol, Purpose::Enrol.nonce(b"another", &key));
    assert_ne!(enrol, Purpose::Enrol.nonce(b"blinded", &[2; 32]));
}
