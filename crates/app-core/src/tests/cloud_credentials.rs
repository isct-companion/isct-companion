use super::*;
use serde_json::Value;

const PASSWORD: &str = "eight888";

/// New passwords count characters, so a passphrase in any script fits; a
/// backup made under the old 8–12 rule still opens with its password.
#[test]
fn new_passwords_follow_the_length_policy_and_old_ones_still_unlock() {
    let shortest = "a".repeat(PASSWORD_LENGTH.min);
    let longest = "密".repeat(PASSWORD_LENGTH.max);
    assert!(validate_password(&shortest).is_ok());
    assert!(validate_password(&longest).is_ok());
    for invalid in [&shortest[1..], &format!("{longest}a"), "twelve chars\n"] {
        assert_eq!(
            validate_password(invalid),
            Err(CredentialEncryptionError::InvalidPassword),
            "{invalid:?}"
        );
    }
    assert_eq!(
        encrypt("{}", PASSWORD),
        Err(CredentialEncryptionError::InvalidPassword)
    );
    let old = encrypt_with_parameters("{}", PASSWORD, [1; 16], [2; 12]).unwrap();
    assert_eq!(decrypt(&old, PASSWORD).unwrap(), "{}");
    for unusable in ["", &format!("{longest}a"), "eight88\n"] {
        assert_eq!(
            decrypt(&old, unusable),
            Err(CredentialDecryptionError::InvalidPassword)
        );
    }
}

#[test]
fn format_and_crypto_round_trip_match_the_existing_contract() {
    let encrypted = encrypt_with_parameters(
        "{\"version\":1}",
        PASSWORD,
        [7; SALT_BYTES],
        [9; NONCE_BYTES],
    )
    .unwrap();
    let file: Value = serde_json::from_slice(&encrypted).unwrap();
    assert_eq!(file["format"], FORMAT);
    assert_eq!(file["formatVersion"], FORMAT_VERSION);
    assert_eq!(file["kdf"], KDF);
    assert_eq!(file["iterations"], KDF_ITERATIONS);
    assert_eq!(file["cipher"], CIPHER);
    assert_eq!(decrypt(&encrypted, PASSWORD).unwrap(), "{\"version\":1}");
}

#[test]
fn reports_format_and_encoding_errors_precisely() {
    assert_eq!(
        decrypt(b"not json", PASSWORD),
        Err(CredentialDecryptionError::InvalidFile)
    );
    let encrypted = encrypt_with_parameters("{}", PASSWORD, [1; 16], [2; 12]).unwrap();
    let mut file: Value = serde_json::from_slice(&encrypted).unwrap();
    file["formatVersion"] = 2.into();
    assert_eq!(
        decrypt(&serde_json::to_vec(&file).unwrap(), PASSWORD),
        Err(CredentialDecryptionError::UnsupportedFormat)
    );
    file["formatVersion"] = FORMAT_VERSION.into();
    file["salt"] = "invalid!".into();
    assert_eq!(
        decrypt(&serde_json::to_vec(&file).unwrap(), PASSWORD),
        Err(CredentialDecryptionError::InvalidSalt)
    );
}

#[test]
fn rejects_wrong_password_tampering_and_oversized_payloads() {
    let encrypted = encrypt_with_parameters("{}", PASSWORD, [3; 16], [4; 12]).unwrap();
    assert_eq!(
        decrypt(&encrypted, "wrong999"),
        Err(CredentialDecryptionError::Authentication)
    );

    let mut file: Value = serde_json::from_slice(&encrypted).unwrap();
    file["ciphertext"] = base64::engine::general_purpose::STANDARD
        .encode(vec![0u8; MAX_PLAINTEXT_BYTES + TAG_BYTES + 1])
        .into();
    assert_eq!(
        decrypt(&serde_json::to_vec(&file).unwrap(), PASSWORD),
        Err(CredentialDecryptionError::InvalidPayload)
    );

    let invalid_utf8 = encrypt_bytes_with_parameters(&[0xff], PASSWORD, [5; 16], [6; 12]).unwrap();
    assert_eq!(
        decrypt(&invalid_utf8, PASSWORD),
        Err(CredentialDecryptionError::InvalidPlaintext)
    );
}

mod backup {
    use super::*;
    use crate::school_auth::{SchoolAuthProfile, SchoolAuthService, SchoolCredentials};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    const NEW: &str = "correct horse battery staple";

    #[derive(Clone, Default)]
    struct MemoryVault(Arc<Mutex<HashMap<String, String>>>);

    impl SecretVault for MemoryVault {
        fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
            self.0.lock().unwrap().insert(account.into(), secret.into());
            Ok(())
        }

        fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
            Ok(self.0.lock().unwrap().get(account).cloned())
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.0.lock().unwrap().remove(account);
            Ok(())
        }
    }

    /// Drive has no headless mode, so the file store is a map that can be
    /// taken offline; the vault, encryption and school logins are real.
    #[derive(Default)]
    struct MemoryFiles {
        files: Mutex<HashMap<String, Vec<u8>>>,
        offline: AtomicBool,
    }

    impl MemoryFiles {
        fn backup(&self) -> Option<Vec<u8>> {
            self.files.lock().unwrap().get(FILE_NAME).cloned()
        }
    }

    impl CredentialFiles for MemoryFiles {
        fn read<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Option<Vec<u8>>> {
            Box::pin(async move {
                if self.offline.load(Ordering::SeqCst) {
                    return Err(DocumentError::failed(
                        crate::error_code::ErrorCode::Network,
                        "offline",
                    ));
                }
                Ok(self.files.lock().unwrap().get(name).cloned())
            })
        }

        fn write<'a>(&'a self, name: &'a str, bytes: Vec<u8>) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                if self.offline.load(Ordering::SeqCst) {
                    return Err(DocumentError::failed(
                        crate::error_code::ErrorCode::Network,
                        "offline",
                    ));
                }
                self.files.lock().unwrap().insert(name.into(), bytes);
                Ok(())
            })
        }

        fn delete<'a>(&'a self, name: &'a str) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                if self.offline.load(Ordering::SeqCst) {
                    return Err(DocumentError::failed(
                        crate::error_code::ErrorCode::Network,
                        "offline",
                    ));
                }
                self.files.lock().unwrap().remove(name);
                Ok(())
            })
        }
    }

    fn login(profile: SchoolAuthProfile, password: &str) -> SchoolCredentials {
        SchoolCredentials {
            username: "student".into(),
            password: password.into(),
            otp_secret: if profile == SchoolAuthProfile::Science {
                "JBSWY3DPEHPK3PXP".into()
            } else {
                String::new()
            },
            matrix: if profile == SchoolAuthProfile::TokyoTech {
                "A".repeat(70)
            } else {
                String::new()
            },
        }
    }

    /// A device holding `logins` the school accepted.
    fn device(logins: &[(SchoolAuthProfile, &str)]) -> Arc<SchoolAuthService> {
        let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
        for (profile, password) in logins {
            auth.promote(*profile, &login(*profile, password)).unwrap();
        }
        auth
    }

    fn wrong_password<T: std::fmt::Debug>(result: Result<T, CredentialBackupError>) -> bool {
        matches!(
            result,
            Err(CredentialBackupError::Decryption(
                CredentialDecryptionError::Authentication
            ))
        )
    }

    /// The password is kept only once the file it opened or wrote agrees
    /// with it, so a failed upload or a change that never reached Drive
    /// cannot leave this device holding a password the backup does not
    /// open. A device that finds a backup restores it, and a wrong password
    /// there never overwrites another device's logins.
    #[tokio::test]
    async fn the_password_is_kept_only_when_the_backup_agrees() {
        use CredentialBackupState::{Locked, Off, On};
        let files = MemoryFiles::default();
        let first_vault = MemoryVault::default();
        let first_school =
            SchoolSessions::new(None, device(&[(SchoolAuthProfile::Science, "password")]));
        let first = CredentialBackup::new(&first_vault, &files);

        assert!(matches!(
            first.enable("too short", &first_school).await,
            Err(CredentialBackupError::Encryption(
                CredentialEncryptionError::InvalidPassword
            ))
        ));
        files.offline.store(true, Ordering::SeqCst);
        assert!(matches!(
            first.enable(NEW, &first_school).await,
            Err(CredentialBackupError::Cloud(_))
        ));
        assert!(first.state().await.is_err(), "nothing known yet");
        files.offline.store(false, Ordering::SeqCst);
        assert_eq!(first.state().await.unwrap(), Off);
        first.enable(NEW, &first_school).await.unwrap();
        assert_eq!(first.state().await.unwrap(), On);

        let second_vault = MemoryVault::default();
        let second_auth = device(&[]);
        let second_school = SchoolSessions::new(None, second_auth.clone());
        let second = CredentialBackup::new(&second_vault, &files);
        let uploaded = files.backup();
        assert_eq!(second.state().await.unwrap(), Locked);
        assert!(wrong_password(
            second
                .enable("a different passphrase", &second_school)
                .await
        ));
        assert_eq!(second.state().await.unwrap(), Locked);
        assert_eq!(files.backup(), uploaded);
        second.enable(NEW, &second_school).await.unwrap();
        assert_eq!(second.state().await.unwrap(), On);
        assert!(second_auth.status().unwrap().science.has_otp);
        assert_eq!(files.backup(), uploaded, "a restore only reads");

        files.offline.store(true, Ordering::SeqCst);
        assert!(first
            .change_password(NEW, "another long passphrase", &first_school)
            .await
            .is_err());
        assert_eq!(first.state().await.unwrap(), On, "as last known, offline");
        files.offline.store(false, Ordering::SeqCst);
        assert_eq!(
            first.state().await.unwrap(),
            On,
            "the password still opens it"
        );

        first.disable().unwrap();
        assert_eq!(first.state().await.unwrap(), Locked);
    }

    /// Any device changes the password for whoever knows the current one, and
    /// any device deletes the copy. The others notice both instead of holding
    /// a password that opens nothing, and no login is lost on the way.
    #[tokio::test]
    async fn any_device_changes_the_password_or_deletes_the_copy() {
        use CredentialBackupState::{Locked, Off, On};
        use SchoolAuthProfile::{Science, TokyoTech};
        const NEXT: &str = "another long passphrase";
        let files = MemoryFiles::default();
        let (first_vault, second_vault) = (MemoryVault::default(), MemoryVault::default());
        let first_school =
            SchoolSessions::new(None, device(&[(Science, "old"), (TokyoTech, "tech")]));
        let first = CredentialBackup::new(&first_vault, &files);
        first.enable(NEW, &first_school).await.unwrap();

        // Never had this copy's password, nor the second account.
        let second_auth = device(&[(Science, "current")]);
        let second_school = SchoolSessions::new(None, second_auth.clone());
        let second = CredentialBackup::new(&second_vault, &files);
        let uploaded = files.backup();
        assert!(wrong_password(
            second
                .change_password("not the password", NEXT, &second_school)
                .await
        ));
        assert!(matches!(
            second.change_password(NEW, "short", &second_school).await,
            Err(CredentialBackupError::Encryption(
                CredentialEncryptionError::InvalidPassword
            ))
        ));
        assert_eq!(files.backup(), uploaded);
        second
            .change_password(NEW, NEXT, &second_school)
            .await
            .unwrap();
        let logins = decrypt(&files.backup().unwrap(), NEXT).unwrap();
        assert!(logins.contains("current") && logins.contains("tech"));
        assert!(!logins.contains("\"old\""), "{logins}");
        assert!(
            !second_auth.status().unwrap().tokyo_tech.saved,
            "a new password signs nobody in"
        );
        assert_eq!(second.state().await.unwrap(), On);
        assert_eq!(first.state().await.unwrap(), Locked);
        assert!(wrong_password(first.enable(NEW, &first_school).await));
        first.enable(NEXT, &first_school).await.unwrap();

        files.offline.store(true, Ordering::SeqCst);
        assert!(second.delete().await.is_err());
        assert_eq!(second.state().await.unwrap(), On, "kept until it is gone");
        files.offline.store(false, Ordering::SeqCst);
        second.delete().await.unwrap();
        assert_eq!(second_vault.load(PASSWORD_ACCOUNT).unwrap(), None);
        assert_eq!(first.state().await.unwrap(), Off);
        assert!(matches!(
            first.change_password(NEXT, NEW, &first_school).await,
            Err(CredentialBackupError::Missing)
        ));
        assert!(first_school.export_credentials().unwrap().contains("tech"));
    }

    /// A backup adds what this device lacks. It neither signs out an account
    /// it does not hold nor puts an older password over one that works, and it
    /// does replace one the school refused.
    #[tokio::test]
    async fn restoring_keeps_the_logins_this_device_already_has() {
        use SchoolAuthProfile::{Science, TokyoTech};
        let restored = |auth: Arc<SchoolAuthService>, files: MemoryFiles| async move {
            let vault = MemoryVault::default();
            let school = SchoolSessions::new(None, auth);
            CredentialBackup::new(&vault, &files)
                .enable(NEW, &school)
                .await
                .unwrap();
            let bundle: serde_json::Value =
                serde_json::from_str(&school.export_credentials().unwrap()).unwrap();
            bundle["accounts"].clone()
        };
        let backup = || async {
            let files = MemoryFiles::default();
            let school = SchoolSessions::new(None, device(&[(Science, "old")]));
            CredentialBackup::new(&MemoryVault::default(), &files)
                .enable(NEW, &school)
                .await
                .unwrap();
            files
        };
        let accounts = restored(
            device(&[(Science, "current"), (TokyoTech, "tech")]),
            backup().await,
        )
        .await;
        assert_eq!(accounts.as_object().unwrap().len(), 2, "{accounts}");
        assert!(accounts.to_string().contains("current"));
        assert!(accounts.to_string().contains("tech"));
        assert!(!accounts.to_string().contains("old"));

        let accounts = restored(device(&[(TokyoTech, "tech")]), backup().await).await;
        assert!(accounts.to_string().contains("tech"));
        assert!(accounts.to_string().contains("old"));

        let refused = device(&[(Science, "current")]);
        let problem = crate::school_session::SchoolSignInProblem {
            kind: crate::school_session::SchoolSignInProblemKind::InvalidCredentials,
            message: "The ID or password was not accepted.".into(),
        };
        assert!(refused
            .record_refusal(Science, &login(Science, "current"), &problem)
            .unwrap());
        let accounts = restored(refused, backup().await).await;
        assert!(accounts.to_string().contains("old"));
        assert!(!accounts.to_string().contains("current"));
    }
}
