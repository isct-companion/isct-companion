use super::*;
#[test]
fn stable_update_admission_and_wakeups_respect_version_and_cadence() {
    assert!(!newer_release("1.1.0", "v1.0.9").unwrap());
    // A dev build is not offered the release it was built on top of, but a dev
    // build of a release candidate still is offered the final release.
    assert!(!newer_release("1.1.3-dev.20261021120000+g0041bff", "v1.1.3").unwrap());
    assert!(newer_release("1.0.0-rc.3.dev.20261021120000", "v1.0.0").unwrap());
    assert!(matches!(
        newer_release("1.0.0", "broken"),
        Err(AppUpdateError::Version(_))
    ));
    assert!(!automatic_updates(&serde_json::json!({"settings":{}})));
    assert!(automatic_updates(
        &serde_json::json!({"settings":{"automaticAppUpdates":true}})
    ));

    // Checks are on until the person turns them off; then nothing is
    // offered in the prompt.
    let unset = serde_json::json!({"settings":{}});
    let off = serde_json::json!({"settings":{"appUpdateChecks":false}});
    assert!(update_checks(&unset));
    assert!(!update_checks(&off));
    assert!(prompts(&unset, "1.3.2", false));
    assert!(!prompts(&off, "1.3.2", false));
    // A check the person started shows its result where they asked.
    assert!(!prompts(&unset, "1.3.2", true));
    // A skipped release is not offered again; the next one is.
    let skipped = serde_json::json!({"settings":{"skippedAppVersion":"v1.3.2"}});
    assert!(!prompts(&skipped, "1.3.2", false));
    assert!(prompts(&skipped, "v1.3.3", false));
}

#[test]
fn ios_is_offered_what_the_app_store_lists() {
    let lookup = |version: &str, url: &str| serde_json::json!({"resultCount":1,"results":[{"version":version,"trackViewUrl":url}]});
    let page = "https://apps.apple.com/jp/app/isctcompanion/id6740000000?uo=4";
    let offered = app_store_release(&lookup("1.3.2", page), "1.3.1")
        .unwrap()
        .unwrap();
    assert_eq!(
        offered,
        AppRelease {
            version: "1.3.2".into(),
            url: page.into()
        }
    );
    assert_eq!(
        app_store_release(&lookup("1.3.1", page), "1.3.1").unwrap(),
        None
    );
    // Not listed in the storefront yet, or a link off the App Store.
    assert_eq!(
        app_store_release(&serde_json::json!({"resultCount":0,"results":[]}), "1.3.1").unwrap(),
        None
    );
    assert_eq!(
        app_store_release(&lookup("1.3.2", "https://example.com/app"), "1.3.1").unwrap(),
        None
    );
}

#[test]
fn last_install_is_judged_by_the_version_that_launched() {
    let record = |phase, message: Option<&str>| InstallRecord {
        phase,
        version: "1.1.4".into(),
        message: message.map(str::to_owned),
        at: "2026-10-19T12:00:00Z".into(),
    };
    // Windows exits before the installer finishes, so `installing` is the
    // success record there; only the running version tells them apart.
    assert_eq!(
        last_install(&record(InstallPhase::Installing, None), "1.1.4").unwrap(),
        LastInstall::Installed {
            version: "1.1.4".into()
        }
    );
    // A blocked installer (Smart App Control) leaves the old version running.
    assert_eq!(
        last_install(&record(InstallPhase::Installing, None), "1.1.3").unwrap(),
        LastInstall::Incomplete {
            version: "1.1.4".into()
        }
    );
    assert_eq!(
        last_install(&record(InstallPhase::Error, Some("denied")), "1.1.3").unwrap(),
        LastInstall::Failed {
            version: "1.1.4".into(),
            message: "denied".into()
        }
    );
}

#[test]
fn android_is_offered_a_newer_release_only_once_its_apk_is_attached() {
    let apk = |version: &str| {
        serde_json::json!({
            "name": format!("IsctCompanion_{version}_android.apk"),
            "browser_download_url": format!("https://github.com/isct-companion/isct-companion/releases/download/v{version}/IsctCompanion_{version}_android.apk"),
        })
    };
    let release = |assets: Vec<Value>| serde_json::json!({ "tag_name": "v1.2.0", "draft": false, "prerelease": false, "assets": assets });
    let offered = android_release(&release(vec![apk("1.2.0")]), "1.1.6")
        .unwrap()
        .unwrap();
    assert_eq!(offered.version, "1.2.0");
    assert!(offered
        .url
        .ends_with("/v1.2.0/IsctCompanion_1.2.0_android.apk"));
    // The release is published before the Android build attaches its APK.
    let dmg = serde_json::json!({ "name": "IsctCompanion_1.2.0_aarch64-apple-darwin.dmg", "browser_download_url": "https://github.com/isct-companion/isct-companion/releases/download/v1.2.0/x.dmg" });
    assert_eq!(android_release(&release(vec![dmg]), "1.1.6").unwrap(), None);
    // Already running it, or an APK hosted anywhere else, is never offered.
    assert_eq!(
        android_release(&release(vec![apk("1.2.0")]), "1.2.0").unwrap(),
        None
    );
    let elsewhere = serde_json::json!({ "name": "IsctCompanion_1.2.0_android.apk", "browser_download_url": "https://example.com/IsctCompanion_1.2.0_android.apk" });
    assert_eq!(
        android_release(&release(vec![elsewhere]), "1.1.6").unwrap(),
        None
    );
    let mut draft = release(vec![apk("1.2.0")]);
    draft["prerelease"] = Value::Bool(true);
    assert_eq!(android_release(&draft, "1.1.6").unwrap(), None);
}

/// A check is due 12 hours after the last answer, kept across launches,
/// and what it found stops showing once that version runs.
#[test]
fn checks_follow_the_last_answer_across_launches() {
    let root = std::env::temp_dir().join(format!("app-updates-{}", uuid::Uuid::new_v4()));
    let (store, _) = crate::data::DataStore::initialize_dir(root.clone()).unwrap();
    let checks = UpdateChecks::new(store.clone(), None);
    // Nothing runs before a shell says which version it is.
    assert_eq!(checks.next_due(), None);
    checks.start("1.3.1".into(), false);
    assert_eq!(checks.next_due(), Some(DateTime::UNIX_EPOCH));

    let checked = crate::clock::now() - Duration::hours(1);
    let record = Record {
        checked_at: Some(checked),
        release: Some(AppRelease {
            version: "1.3.2".into(),
            url: "https://github.com/isct-companion/isct-companion/releases/tag/v1.3.2".into(),
        }),
    };
    std::fs::create_dir_all(checks.record_path().parent().unwrap()).unwrap();
    std::fs::write(checks.record_path(), serde_json::to_vec(&record).unwrap()).unwrap();

    let next_launch = UpdateChecks::new(store.clone(), None);
    next_launch.start("1.3.1".into(), false);
    assert_eq!(next_launch.next_due(), Some(checked + Duration::hours(12)));
    let found = next_launch.current().unwrap();
    assert_eq!(
        found.release.as_ref().map(|r| r.version.as_str()),
        Some("1.3.2")
    );
    assert!(found.prompt);

    let updated = UpdateChecks::new(store, None);
    updated.start("1.3.2".into(), true);
    assert_eq!(updated.next_due(), Some(DateTime::UNIX_EPOCH));
    assert_eq!(updated.current().unwrap().release, None);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn desktop_is_offered_a_newer_published_release() {
    let release = serde_json::json!({ "tag_name": "v1.2.0", "draft": false, "prerelease": false });
    let offered = desktop_release(&release, "1.1.6").unwrap().unwrap();
    assert_eq!(offered.version, "1.2.0");
    assert!(offered.url.ends_with("/releases/tag/v1.2.0"));
    assert_eq!(desktop_release(&release, "1.2.0").unwrap(), None);
}
