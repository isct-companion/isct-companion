# Android app

Jetpack Compose shell over the Rust core (`crates/app-core` through the Kotlin
SDK in `bindings/kotlin`). It is a screen-for-screen translation of the SwiftUI
shell, so both phones look and behave alike: the shell renders Core read models,
forwards intents and implements the platform ports; it keeps no business state
of its own. Design: the `approach/mobile-*` decisions in [STATUS.md](../../STATUS.md).

## Build and run

Needs a JDK 17 or newer (`JAVA_HOME`), `kotlinc` on `PATH`, the Android SDK
(platforms 34 and 37, build tools), NDK 28 and the Rust Android targets
(`rustup target add aarch64-linux-android x86_64-linux-android`). The app links
the Core SDK at `bindings/kotlin/artifacts/app-core.aar`; one command builds
it and then the debug APK:

```bash
yarn android:debug
```

Without `ANDROID_HOME`/`NDK_HOME` the builder takes the SDK from
`apps/android/local.properties` (Android Studio writes it) and the NDK version
`app/build.gradle.kts` pins. `sdk:android` builds only the AAR;
`ISCT_SDK_PROFILE=dev` builds Core faster but opens the session slowly.

On Windows: Android Studio's bundled JDK works. Its Kotlin plugin compiler is
not a full distribution; put the standalone `kotlin-compiler-2.2.21` (the
version CI pins) on `PATH`, unzipped to a folder whose name is at most eight
characters with no dot (e.g. `%USERPROFILE%\tools\kt2221`), since `kotlinc.bat`
otherwise starts from the 8.3 short path and misses its own stdlib
("unresolved reference 'println'"). yarn 4 needs `corepack enable` once.

```bash
cd apps/android && ./gradlew :app:installDebug
```

`--no-ocr` leaves out the arm64 OCR runtime that reads the Matrix card. The app
packages arm64 only (`abiFilters`); run it on a phone or an arm64 emulator
image. Rebuild the AAR whenever Core changes:
UniFFI checks signatures when the library loads.

## Layout

| Path | Content |
|---|---|
| `core/AppModel.kt` | Owns the `Session`: subscription, read models (`today`, `assignmentBoard`, `timetableWeeks`, `courseDetail`), intents and lifecycle facts |
| `core/AppModel*.kt` | Campus map, hand-in, cloud backup and school account adapters for the same session |
| `core/SchoolBrowserHost.kt` | `NativeBrowser`: one resident WebView per school site, driven by Core; injects Core's scripts after each load |
| `core/WebRouter.kt` | Which school page is on screen; `openSchool` and the visibility fact |
| `core/WebCookieSeed.kt` | `NativeWebCookies`: writes Core's verified sign-in cookies into the WebView store before a school page opens; clears every school site only (WebView cannot clear one account's), on reset or the person's choice after a sign-out; Core never reads it |
| `core/KeystoreVault.kt` | `NativeVault`: secrets sealed with an Android Keystore AES-GCM key, kept on this device |
| `core/NotificationScheduler.kt` | Reports permission and stored alarms, then applies Core's reminder plan through `AlarmManager` and `NotificationManager` |
| `core/DriveTokens.kt` | `NativeDriveTokens`: drive.appdata tokens from Google Identity's authorization API; Core owns every Drive request |
| `CampusPrintService.kt` | The campus printer as a system print service: every app's print dialog lists it, the system renders the PDF, Core verifies the student ID and sends it over LPD |
| `BackgroundWake.kt` | The WorkManager wake that runs Core's `backgroundWake` out of front |
| `features/*` | 今日 (class stack, exams and the quarter's assignments) · 時間割 (week picker, session marks, quarter .ics) · 授業 (wide windows) · ウェブ · 設定 (school accounts with the OTP authenticator setup, notifications, study profile, data updates, backup, ウェブ, reset), course and assignment pages |
| `features/map` | The campus map: a MapLibre `MapView` over OpenFreeMap's base map (OpenStreetMap data; no key, no Google Play services) drawing Core's map page. Core owns the page (`campusMapOpen`, `campusMapSend`, `campusMapSearch`, `campusMapClose`), as on iOS: what is selected (one way in by stable id for taps, marks, search and course rooms), which building and floor the visible part of the map brings into focus, the card and its maps links (always Google Maps on Android, which has no Apple Maps; Core ignores the `mapsApp` setting there) and where the camera goes. `FloorMapView.kt` paints each scene by role in theme colours (one GeoJSON source and style layer per role, line widths in metres, MapLibre's own symbol collision), reports the part of the map the controls leave visible and tells its own framings from the person's moves; `CampusMapScreen.kt` holds the one bottom panel that search, its results and the place card share, the level picker and the position button. `CampusMapSearch.kt`, `CampusMapCard.kt` and `CampusMapLevelPicker.kt` draw the controls, and `CampusMapLocation.kt` handles position permission and lookup. Opened full screen from a course's rooms, 今日's next class, or 今日's map button to browse; the blue dot is asked for when the person taps the position button. `yarn sdk:android` builds the SDK with the `campus-map` feature |
| `res/drawable/campus_map_*.xml` | The map's 14 amenity and entrance icons, converted from the iOS SVGs and tinted where drawn; `amenityDrawable` names each by Core's amenity key |
| `design/LmsContent.kt` | LMS text (`fromHtml`) and the material opener: Core downloads, a viewer app shows it through the `FileProvider` |
| `design/SyncStatus.kt` | Core's sync snapshot in words: the title-bar indicator, the connection sheet, the 今日 banner |
| `app/isct/design/IsctTokens*.kt` | Tokens generated by `yarn design:tokens`; do not edit |

## Differences from iOS

- 今日's 課題 renders the quarter's one Core task timeline (`AssignmentBoard.today`),
  the same groups desktop shows; すべて opens the full record
  (`AssignmentBoard.record`) with submitted work and hidden rows to restore.
- The campus printer is in every app's system print dialog
  (`CampusPrintService.kt`), with nothing to set up: Android enables the
  print service on install. A job is billed to the student ID of the saved
  Tokyo Tech Portal account and needs ScienceTokyo Wi-Fi; a failure is the
  system's print notification, with its retry. iOS has no print service an
  app can provide.
- The campus map draws with MapLibre over OpenFreeMap's base map rather than
  MapKit over Apple's; footprints sit under the base map's labels and the
  floor above them, as on iOS. MapLibre paints the marks into its one
  surface, so `FloorMapView.kt` lays an unpainted box over each mark in view
  for TalkBack: it reads the mark's name and picks a room or an entrance as
  a tap does. The panel is Material's bottom sheet at the bottom on every
  window size (iOS moves it to the leading edge in a wide one), and a card
  folds to its header, its one other stop; the position button follows the
  person until they move the map, with no heading mode.
- The building's floors as a stack seen at an angle (`Stack`), to show
  whether a room is above or below the way in, are drawn as on iOS (this
  fork): Core gives each floor a height (the export's street floor at 0)
  and its shapes, and the shell draws the stack over the map rather than in
  it, needing only the map's ground projection: each point at a height is
  projected through the ground point on the same line of sight from
  MapLibre's camera (`Sight`), which stands where MapLibre's field of view
  puts it (MapKit gives its camera's distance instead). The floors are outlines, the floor picked
  with its corridors and rooms and each floor named at its side; the
  building's footprint at the street floor is the ground over the floors
  under it, and thins while one of them is picked; the selected room is a
  block in the accent over everything; the entrances keep the flat map's
  icons on the floor picked, and every floor with a way in is named so,
  in the stack and in the level picker. Picking a building goes to its
  street floor. Panning the stack onto another building moves it there,
  by the flat map's focus rule over the near half of the view (the far
  half is foreshortened); turning or tilting does not. A room string that
  names a room on the plans (from a course
  or 今日) opens the map as the stack straight away.
- Logins stay on the device (Keystore); there is no iCloud Keychain to share
  them with the desktop app.
- The quarter export is a share button in the 時間割 header rather than a long
  press on the tab, and opened files go to a viewer app instead of Quick Look.
- 授業 is a tab only on windows at least 600 dp wide; there is no two-pane
  split beside the course list yet.
- Reminders are exact alarms once the person allows exact alarms in system
  settings; otherwise Android may deliver them up to 10 minutes late.
- First-run tips (`design/Guide.kt`, modelled on desktop's `guide.tsx`) cover
  the week swipe with session marks, lesson marks, assignment swipes and the
  ウェブ title's site list.
- Hiding an assignment by swiping left commits once the row passes the
  threshold, with the system snackbar's undo; iOS reveals a 非表示 button and
  never hides on a long pull alone. The Material swipe-to-dismiss row has no
  revealed-button state, and the undo covers the slip.
- ウェブ switches sites from its title as iOS does, but has no long press on
  the tab item: Material's navigation bar offers none. Our floating controls
  are Material surfaces, not Liquid Glass; the motion (`design/Motion.kt`:
  rolling figures, a course growing out of what was tapped) is Compose's own.

## Verified

On an API 35 x86_64 emulator against a copy of a real desktop `school.db`:
first launch shows the connect card; 今日 (no-class day), 時間割 with week
swipe, 課題 with swipe hide, undo, pin and restore from the record, course
detail, the pushed T2SCHOLA page and the ウェブ tab (SSO login page in the
resident WebView), the settings sheet, the notification permission prompt and
the alarms scheduled from Core's plan, light and dark. Not exercised: sign-in
past the login page, pulls, and a reminder actually firing.

The dev-profile SDK takes about 30 s to open the session on that emulator;
build the SDK with the release profile for real use.

## Not yet

Recognition of a real Matrix card on an arm64 device, Google Drive sign-in on a
device (needs the Android OAuth client registered with the signing
certificate's SHA-1), widgets (Glance) and the tablet two-pane 授業 split.

UI strings are keyed by namespaced message keys (`settings.reset.caches.title`)
and read at runtime from the desktop's `resources/locales` catalogs, packaged
as assets (`design/Localization.kt`), so the language follows
`settings.locale`. `en.json` holds every key with its English copy; a test in
`apps/desktop/tests` checks that each key used here exists.
