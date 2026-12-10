use super::*;

#[test]
fn update_offers_respect_versions_and_user_preferences() {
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
    assert!(prompts(&unset, "1.3.2"));
    assert!(!prompts(&off, "1.3.2"));
    // A skipped release is not offered again; the next one is.
    let skipped = serde_json::json!({"settings":{"skippedAppVersion":"v1.3.2"}});
    assert!(!prompts(&skipped, "1.3.2"));
    assert!(prompts(&skipped, "v1.3.3"));
}

/// Each platform reads its own listing: a newer version is offered from
/// where that platform installs it, and from nowhere else.
#[test]
fn a_listing_offers_its_newer_version_from_the_platforms_own_source() {
    // The desktop reads the manifest the native updater installs from.
    let manifest = serde_json::json!({
        "version": "1.2.0",
        "pub_date": "2026-12-07T00:00:00+00:00",
        "platforms": {"darwin-aarch64": {"signature": "s", "url": "https://github.com/isct-companion/isct-companion/releases/download/desktop-updates/x.app.tar.gz"}},
    });
    let desktop = desktop_release(&manifest, "1.1.6").unwrap().unwrap();
    assert_eq!(desktop.version, "1.2.0");
    assert!(desktop.url.ends_with("/releases/tag/v1.2.0"));
    assert_eq!(desktop_release(&manifest, "1.2.0").unwrap(), None);

    let listing = |url: &str| serde_json::json!({"version": "1.2.0", "url": url});
    let apk = "https://github.com/isct-companion/isct-companion/releases/download/v1.2.0/IsctCompanion_1.2.0_android.apk";
    assert_eq!(
        mobile_release(&listing(apk), "1.1.6", DOWNLOADS).unwrap(),
        Some(AppRelease {
            version: "1.2.0".into(),
            url: apk.into(),
            notes: Vec::new(),
        })
    );
    let page = "https://apps.apple.com/app/id6821631471";
    assert_eq!(
        mobile_release(&listing(page), "1.1.6", APP_STORE)
            .unwrap()
            .map(|release| release.url),
        Some(page.into())
    );
    // Already running it, or a download hosted anywhere else, is never offered.
    assert_eq!(
        mobile_release(&listing(apk), "1.2.0", DOWNLOADS).unwrap(),
        None
    );
    for elsewhere in ["https://example.com/IsctCompanion_1.2.0_android.apk", page] {
        assert_eq!(
            mobile_release(&listing(elsewhere), "1.1.6", DOWNLOADS).unwrap(),
            None
        );
    }
    assert_eq!(
        mobile_release(&listing(apk), "1.1.6", APP_STORE).unwrap(),
        None
    );
    // A listing that names no version was not read: it never means current.
    let unversioned = serde_json::json!({"url": apk});
    assert!(matches!(
        mobile_release(&unversioned, "1.1.6", DOWNLOADS),
        Err(AppUpdateError::Network(_))
    ));
    assert!(desktop_release(&serde_json::json!({}), "1.1.6").is_err());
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
fn the_update_prompt_lists_the_changes_the_release_notes_name() {
    // The notes of a real release, as its tag serves them.
    let notes = release_notes(include_str!("../../../../docs/releases/1.4.0.md"));
    assert_eq!(notes.len(), 18);
    assert_eq!(
        notes[0],
        "On Windows, campus print jobs no longer fail in the print spooler."
    );
    assert!(notes.iter().all(|item| !item.starts_with("- ")));
    // An item wrapped over two lines is one change; a heading is none.
    assert_eq!(
        release_notes(
            "## Fixes
- One
  continued

- Two"
        ),
        ["One continued", "Two"]
    );
    // Only a release has a tag and notes to read.
    assert_eq!(
        notes_url("v1.4.2").as_deref(),
        Some("https://raw.githubusercontent.com/isct-companion/isct-companion/v1.4.2/docs/releases/1.4.2.md")
    );
    assert_eq!(notes_url("1.4.2-dev.20261206"), None);
    assert_eq!(notes_url("../main"), None);
}
