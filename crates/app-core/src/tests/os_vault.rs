use super::*;

// Every case here is refused before the system's vault is asked: a test never
// touches the keychain of the computer it runs on.
#[test]
fn unknown_accounts_and_unusable_secrets_never_reach_the_vault() {
    let vault = OsVault::local("isctcomp-test");
    for refused in [
        vault.store("untrusted-account", "x"),
        vault.load("untrusted-account").map(|_| ()),
        vault.delete("untrusted-account"),
    ] {
        assert_eq!(refused, Err(SecretError::InvalidAccount));
    }
    for secret in [String::new(), "x".repeat(64 * 1024 + 1)] {
        assert_eq!(
            vault.store("school-accounts", &secret),
            Err(SecretError::InvalidPayload)
        );
    }
}

// Only the school logins synchronize, and only for a build that says it may:
// any other would fail on the missing entitlement.
#[cfg(target_os = "macos")]
#[test]
fn only_an_entitled_builds_school_logins_go_to_icloud_keychain() {
    let synced = |vault: OsVault, account| vault.synced(account).unwrap().is_some();
    assert!(synced(
        OsVault::with_icloud_keychain("test"),
        "school-accounts"
    ));
    assert!(!synced(
        OsVault::with_icloud_keychain("test"),
        "school-session-science"
    ));
    assert!(!synced(OsVault::local("test"), "school-accounts"));
}
