# Mobile distribution

Merging a verified `release/X.Y.Z` into `main` creates or fast-forwards `vX.Y.Z` and starts two workflows beside the Desktop release:

| Workflow | Output | Where it goes |
|---|---|---|
| `android-release.yml` | `IsctCompanion_<version>_android.apk` (arm64 only) | Attached to the version's GitHub release, which the Desktop release workflow opens as a draft and publishes after attaching its installers; also kept as a run artifact |
| `ios-release.yml` | `IsctCompanion_<version>_<build>.ipa` and `IsctCompanion_<version>_ios-dSYMs.zip` | The IPA is uploaded to TestFlight with its symbols; on a tag a copy without `Symbols/` is attached to the GitHub release as `IsctCompanion_<version>_ios.ipa` for sideloading, with the dSYMs zip beside it; both kept as run artifacts |

The ready `release/X.Y.Z` PR to `main` builds and signs both mobile packages.
New versions and [same-version refreshes](desktop-release.md#refresh-the-current-stable-version)
use this flow.
It runs `:app:lintVitalRelease` and requires the Android keystore and iOS export
configuration. No TestFlight upload runs on the release branch. Tag workflows
download the packages from the same verified candidate run as desktop. The
TestFlight job reads the build number from the signed IPA.
A manual dispatch on an ordinary branch still builds without publishing.

When `IOS_TESTFLIGHT_ENABLED` is true, a manual iOS run signs, archives and
exports the IPA. To upload on a manual run, select the verified release tag
and enable `upload_testflight`. Automatic release dispatches enable the
TestFlight upload when this variable is enabled.

If a mobile upload fails, rerun the failed upload job while the candidate artifact
is still available (14 days). It downloads the existing APK or IPA. Android
also downloads the R8 mapping for signed builds, iOS its dSYMs. The TestFlight
and GitHub uploads can be retried independently. To dispatch Android again,
select `main` and supply `release_tag=vX.Y.Z` and the original `source_run_id`.
The update service accepts a dispatch on `main` or a push of that version tag.
The dispatch verifies the tag's source even if `main` has advanced.

## Android

A manual build without signing secrets produces a debug-signed APK named
`…_android-debug.apk`. It installs, but every run signs it with a different
key, so it cannot update an earlier install. For releases, create one release
key and keep it forever: Android refuses updates signed by another key.

```bash
keytool -genkeypair -v -keystore isctcompanion-release.keystore -alias isctcompanion \
  -keyalg RSA -keysize 4096 -validity 36500
base64 -i isctcompanion-release.keystore | gh secret set ANDROID_KEYSTORE
gh secret set ANDROID_KEYSTORE_PASSWORD
gh secret set ANDROID_KEY_ALIAS --body isctcompanion
gh secret set ANDROID_KEY_PASSWORD
```

Back up the keystore and its passwords outside the repository.

The `versionCode` is derived from the version (`1.1.8` → `10108`), so each
release updates the previous one.

Google Drive authorization matches the APK's package and signing certificate.
The release client in `config/oauth-clients.yaml` is registered for
`app.isctcompanion` with SHA-1
`8D:A3:F4:A1:0E:BC:06:12:74:C7:D6:58:3B:B3:9E:0B:13:8E:A1:8C`.
Keep the separate debug client for local builds. If distributing through Google
Play App Signing, register its app signing certificate as another Android client
before testing the Play-delivered APK. Check `ANDROID-DRIVE-SIGNIN` with the
release APK and an account outside the OAuth test-user list before release.

## iOS

Uploading is off until the repository variable is set:

```bash
gh variable set IOS_TESTFLIGHT_ENABLED --body true
```

Until then the job only checks that the app compiles for a device.

The workflow uses manual signing for team `FB7AL944GK` and five bundle IDs,
the app `app.isctcompanion` and its share, open, print and widget extensions, using these repository secrets:

| Secret | Content |
|---|---|
| `IOS_CERTIFICATE` | Base64 Apple Distribution `.p12`, including its private key |
| `IOS_CERTIFICATE_PASSWORD` | Password for that `.p12` |
| `IOS_MOBILE_PROVISION` | Base64 App Store distribution `.mobileprovision` for the app (`app.isctcompanion`) |
| `IOS_SHARE_MOBILE_PROVISION` | Base64 App Store distribution `.mobileprovision` for the share extension (`app.isctcompanion.share`) |
| `IOS_OPEN_MOBILE_PROVISION` | Base64 App Store distribution `.mobileprovision` for the "Hand in assignment" action extension (`app.isctcompanion.open`) |
| `IOS_PRINT_MOBILE_PROVISION` | Base64 App Store distribution `.mobileprovision` for the "Print via campus printer" action extension (`app.isctcompanion.print`) |
| `IOS_WIDGETS_MOBILE_PROVISION` | Base64 App Store distribution `.mobileprovision` for the widget extension (`app.isctcompanion.widgetkit`) |
| `APPLE_API_KEY_ID` | App Store Connect API key ID |
| `APPLE_API_ISSUER` | API issuer ID |
| `APPLE_API_PRIVATE_KEY` | Raw `.p8` private key used to upload builds |

All five profiles are made with the same Apple Distribution certificate, and
their App IDs have the App Group `group.app.isctcompanion` (for shared files and widget snapshots). A profile made before its App ID had the
group lacks the entitlement: regenerate it after ticking App Groups.

The job fails before building if a secret is missing, a profile has expired,
belongs to another app/team, is not an App Store profile or lacks the App
Group, or the certificate does not match all five profiles.
It installs the supplied certificate and profile, then explicitly selects them
for both archive and export. It does not create cloud-managed certificates or
refresh profiles. Renew the existing secrets when their signing materials expire.

Both the iOS and the Android release builds also read the floor photo upload
key, the repository secret `ISCT_FLOOR_PHOTO_KEY` and variable
`ISCT_FLOOR_PHOTO_KID`, which must match an entry of the Homepage project's
`FLOOR_PHOTO_KEYS` (Homepage README, "楼层照片上传"). Core compiles the key in
masked; a build without it simply offers no photo upload. To rotate, add the
new `kid` to `FLOOR_PHOTO_KEYS`, update the secret and variable, release, and
drop the oldest `kid` a release later.

The app declares `ITSAppUsesNonExemptEncryption = NO` (only the system's
HTTPS), so App Store Connect does not hold an upload for an export compliance
answer.

The IPA on the GitHub release is the App Store-signed one without the
`Symbols/` folder App Store Connect uses; the release's dSYMs zip symbolicates
a crash report from a sideloaded copy. Sideloading tools (AltStore,
Sideloadly) re-sign it with the person's own Apple account, which needs room
for four App IDs (the app and its three extensions). Such an account
usually lacks the iCloud container, so the app checks its embedded profile
(`CloudKitStore.available`) and backs up through Google Drive or a file
instead of opening CloudKit, which would trap.

## Updates

Core checks for a newer version on every launch and every 12 hours after that
(`app_updates`). Each platform reads its own listing, written once by one
writer:

- Android reads `https://api.isctcomp.app/version/android` (`{version, url}`,
  the url under this repository's release downloads). After the signed APK
  is attached, the Android release workflow attaches `android.json` and
  sends the same listing to the Android release publisher using a short-lived
  GitHub Actions OIDC token. The publisher accepts the Android release workflow
  and writes the `android` key of `APP_VERSIONS`. The API Worker also reads
  the published `android.json` hourly, so a lost push is recovered without
  rerunning the release.
- iPhone and iPad read `https://api.isctcomp.app/version/ios`. App Store
  Connect sends version state changes to
  `https://api.isctcomp.app/app-store/webhook`. The API Worker stores the
  version Apple reports ready for distribution. Configure its secrets on the
  `isct-companion-api` Worker. The update offer opens the App Store.
- The desktop app reads `https://api.isctcomp.app/version/desktop`
  ([desktop release](desktop-release.md)). Every platform's prompt shows the
  notes `https://api.isctcomp.app/release-notes/<version>.md` serves.
- A listing the app cannot read, a missing one (404) included, is never
  taken for "up to date": Core keeps the last answer, retries with the
  shared backoff, and a check the person starts says it failed.

On Android 今日 offers the newer version. 「アップデート」 downloads it
with the system's download manager and opens the system installer, where the
person confirms; Android refuses an APK signed by another key.

After upload, wait for Apple to process the build. Assign it to a TestFlight
group (or enable automatic distribution for an internal group); external testing
also requires Beta App Review. Check `IOS-TESTFLIGHT-RELEASE` in the manual checks.

Build numbers are the UTC time of the run (`YYYYMMDDHHMM`), so each upload is
newer than the last. The marketing version is the release version.

## App Store

`app-store.yml` promotes an existing TestFlight build; it does not rebuild or
upload an IPA. It uses the same three `APPLE_API_*` secrets as the iOS workflow,
with fastlane pinned in `scripts/app-store/Gemfile.lock`.

For the first submission, run **Release / App Store Metadata** manually with the marketing
version and mode `prepare`. This updates the editable store version, uploads
the screenshots in `resources/app-store/screenshots/`, checks their order,
checksums and processing state, and selects the newest valid build of exactly
that version. An optional build number selects a specific upload. Mode `inspect`
only reads the current store status. The `app-store-status` artifact contains
version/build state, localized screenshot receipts and age-rating answers;
it excludes API keys and review contacts.

Complete the developer agreement, privacy answers and availability in App Store
Connect before the first submission. The account holder's listing declarations
and review notes live in `apps/ios/appstore/metadata.json`. The workflow applies
those notes and the sign-in requirement while preserving review contacts, and
sets each language's search keywords from the same file (100 characters at
most); the other listing texts are edited in App Store Connect. The
notes distinguish the usable signed-out app from optional university features
that still need a university account; they do not promise a demo account.
An unanswered age-rating questionnaire is initialized from the account holder's
confirmed answers in `resources/app-store/age-rating.json`, including Shared
Location and Dating and Relationships. Completed answers are preserved on later
releases. Review the file and the saved declaration when app capabilities change.
The first price schedule is initialized as free, with Japan as the base
territory. Existing pricing and territory availability are preserved. A missing
content-rights declaration is filled from the confirmed listing metadata.
Run mode `submit` to submit for review and release automatically after approval.
Apple's review is still required; a successful workflow is not an approval.

Once the first listing is ready, enable automatic App Store promotion:

```bash
gh variable set IOS_APP_STORE_ENABLED --body true
```

After a successful TestFlight upload, **Release / iOS** passes that upload's
marketing version and build number to **Release / App Store Metadata**. It waits up to
30 minutes for Apple to process that exact build, applies the checked-in
screenshots and `docs/releases/<version>.md` as What's New, and selects the
build. An initial release submits
for App Store review with automatic release after approval. A same-version
refresh only updates the editable App Store draft. Turning the variable off
keeps TestFlight uploads running. Re-running a version already submitted leaves
its selected build and metadata in place. An older run cannot rename a newer
editable version.
