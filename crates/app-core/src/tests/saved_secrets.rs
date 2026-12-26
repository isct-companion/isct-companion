use super::*;
use crate::Core;
use app_infra::vault::SecretVault;
use app_rules::error::Coded;
use app_school::session::auth::SchoolCredentials;

struct Answer(Mutex<Result<(), OwnerCheckError>>);

impl OwnerCheck for Answer {
    fn verify(&self) -> BoxFuture<'_, Result<(), OwnerCheckError>> {
        Box::pin(async { self.0.lock().unwrap().clone() })
    }
}

const ALL: [SavedSecret; 7] = [
    SavedSecret::SciencePassword,
    SavedSecret::TokyoTechPassword,
    SavedSecret::Matrix,
    SavedSecret::OtpSetup,
    SavedSecret::OtpLink,
    SavedSecret::OtpQr,
    SavedSecret::BackupPassword,
];

// No saved secret leaves Core, or is even read from the vault, until the
// device check passed; a shell that installed no check gets nothing.
#[tokio::test]
async fn every_saved_secret_waits_for_the_device_check() {
    let store = crate::test_support::data("app-core-secrets");
    let vault = app_infra::vault::secret_parts::tests::LimitedVault::with_limit(None);
    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    for (profile, password, otp, matrix) in [
        (
            SchoolAuthProfile::Science,
            "science-password",
            "JBSWY3DPEHPK3PXP",
            String::new(),
        ),
        (SchoolAuthProfile::TokyoTech, "tech-password", "", "A".repeat(70)),
    ] {
        let credentials = SchoolCredentials {
            username: "student".into(),
            password: password.into(),
            otp_secret: otp.into(),
            matrix,
        };
        auth.promote(profile, &credentials).unwrap();
    }
    vault
        .store(credentials::PASSWORD_ACCOUNT, "backup-password")
        .unwrap();
    let core = Core::new(store, auth);

    let before = vault.touched.lock().unwrap().len();
    for secret in ALL {
        let error = core.read_saved_secret(secret).await.unwrap_err();
        assert_eq!(error.code().name(), "device-check-failed");
    }
    let check = Arc::new(Answer(Mutex::new(Ok(()))));
    core.attach_owner_check(check.clone());
    for (refusal, code) in [
        (OwnerCheckError::Cancelled, "cancelled"),
        (OwnerCheckError::NoDeviceLock, "device-lock-missing"),
    ] {
        *check.0.lock().unwrap() = Err(refusal);
        for secret in ALL {
            let error = core.read_saved_secret(secret).await.unwrap_err();
            assert_eq!(error.code().name(), code);
        }
    }
    assert_eq!(vault.touched.lock().unwrap().len(), before);

    *check.0.lock().unwrap() = Ok(());
    let mut read = Vec::new();
    for secret in ALL {
        read.push(core.read_saved_secret(secret).await.unwrap());
    }
    assert_eq!(read[0], "science-password");
    assert_eq!(read[1], "tech-password");
    assert_eq!(read[2], vec!["A".repeat(10); 7].join("\n"));
    assert_eq!(read[3], "JBSWY3DPEHPK3PXP");
    assert!(read[4].starts_with("otpauth://totp/"));
    assert!(read[5].contains("<svg"));
    assert_eq!(read[6], "backup-password");

    // That one check opened them all: the system is not asked again, until the
    // app is put away or an account is removed.
    *check.0.lock().unwrap() = Err(OwnerCheckError::Cancelled);
    for secret in ALL {
        core.read_saved_secret(secret).await.unwrap();
    }
    core.lock_saved_secrets();
    assert!(core.read_saved_secret(SavedSecret::Matrix).await.is_err());
    *check.0.lock().unwrap() = Ok(());
    core.read_saved_secret(SavedSecret::Matrix).await.unwrap();
    *check.0.lock().unwrap() = Err(OwnerCheckError::Cancelled);
    core.delete_credentials(SchoolAuthProfile::Science)
        .await
        .unwrap();
    for secret in ALL {
        let error = core.read_saved_secret(secret).await.unwrap_err();
        assert_eq!(error.code().name(), "cancelled");
    }

    // Signed out after the page was drawn: the check passes, nothing shows.
    *check.0.lock().unwrap() = Ok(());
    assert!(matches!(
        core.read_saved_secret(SavedSecret::SciencePassword).await,
        Err(SavedSecretError::Missing)
    ));
    core.shutdown().await;
}

// A check counts for five minutes on whichever clock ran further: the
// monotonic one misses sleep, and a clock set back must not reopen anything.
#[test]
fn a_passed_check_counts_for_five_minutes_of_either_clock() {
    let passed = Confirmed::now();
    let after = |awake: u64, wall: u64| Confirmed {
        at: passed.at + Duration::from_secs(awake),
        wall: passed.wall + Duration::from_secs(wall),
    };
    assert!(passed.still_counts(after(299, 299)));
    assert!(!passed.still_counts(after(300, 300)));
    assert!(!passed.still_counts(after(10, 300)));
    assert!(!passed.still_counts(after(300, 10)));
    assert!(!passed.still_counts(Confirmed {
        wall: passed.wall - Duration::from_secs(1),
        ..passed
    }));
}

/// A prompt that stays open until it is given its answer.
struct Slow(tokio::sync::Semaphore, tokio::sync::Notify);

impl OwnerCheck for Slow {
    fn verify(&self) -> BoxFuture<'_, Result<(), OwnerCheckError>> {
        Box::pin(async {
            self.1.notify_one();
            self.0.acquire().await.unwrap().forget();
            Ok(())
        })
    }
}

// The system cancels an open prompt when a second one comes, so two readers
// share one: with a single answer to give, a second prompt would never end.
#[tokio::test]
async fn two_readers_share_one_prompt() {
    let prompt = Arc::new(Slow(tokio::sync::Semaphore::new(0), tokio::sync::Notify::new()));
    let gate = OwnerGate::default();
    let _ = gate.check.set(prompt.clone());
    let answer = async {
        prompt.1.notified().await;
        prompt.0.add_permits(1);
    };
    let both = async { tokio::join!(gate.pass(), gate.pass(), answer) };
    let (first, second, ()) = tokio::time::timeout(Duration::from_secs(5), both)
        .await
        .unwrap();
    assert_eq!((first, second), (Ok(()), Ok(())));
}

// A prompt still open when the window closes answers for a page nobody looks
// at any more: passing it shows nothing and opens nothing.
#[tokio::test]
async fn a_prompt_answered_after_locking_opens_nothing() {
    let prompt = Arc::new(Slow(tokio::sync::Semaphore::new(0), tokio::sync::Notify::new()));
    let gate = Arc::new(OwnerGate::default());
    let _ = gate.check.set(prompt.clone());
    let asking = tokio::spawn({
        let gate = gate.clone();
        async move { gate.pass().await }
    });
    prompt.1.notified().await;
    gate.close();
    prompt.0.add_permits(1);
    assert_eq!(asking.await.unwrap(), Err(OwnerCheckError::Cancelled));
    assert!(gate.state().confirmed.is_none());
}
