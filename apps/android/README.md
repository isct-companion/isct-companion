# Android app

Jetpack Compose shell over the Rust core (the `app-core` facade through the Kotlin
SDK in `bindings/kotlin`). It is a screen-for-screen translation of the SwiftUI
shell, so both phones look and behave alike: the shell renders Core read models,
forwards intents and implements the platform ports; it keeps no business state
of its own. Design: the `approach/mobile-*` decisions in slotledger (`npx slotledger status`).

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
| `core/AppModel.kt` | Owns the `Session`, its subscription and lifecycle facts, and holds one object per subject (`records`, `assignments`, `courses`, `timetable`, `settings`, `exams`, `accounts`, `sync`, `backup`, `map`, …), each a file of its name in `core/` with that subject's reads and named actions |
| `core/CoreClient.kt`, `core/CoreRead.kt` | How every subject talks to Core: reads, and writes that go on when the page is left (`change`, `save`, `carryOut`); `rememberCoreRead` gives a screen the three states of a read: loading, a value, failed |
| `App.kt`, `AppTabs.kt`, `AppPages.kt`, `Routes.kt`, `Navigator.kt` | The tabs and the typed routes behind them |
| `core/SchoolBrowserHost.kt` | `NativeBrowser`: one resident WebView per school site, driven by Core; injects Core's scripts after each load. A sign-in by hand opens in a view over a WebView profile of its account (`sign-in-…`), which the host empties before and after |
| `core/WebRouter.kt` | The web tab and pushed school pages, each its own surface: `openSchool(site, surface, entry)` claims Core's foreground, `leaveSchool(surface)` releases it |
| `core/WebCookieSeed.kt` | `NativeWebCookies`: writes Core's verified sign-in cookies into the WebView store before a school page opens; clears every school site only (WebView cannot clear one account's), on reset or the person's choice after a sign-out; Core reads only the store of a sign-in by hand |
| `core/KeystoreVault.kt` | `NativeVault`: secrets sealed with an Android Keystore AES-GCM key, kept on this device |
| `core/NotificationScheduler.kt` | Reports permission and stored alarms, then applies Core's reminder plan through `AlarmManager` and `NotificationManager` |
| `core/DriveTokens.kt` | `NativeDriveTokens`: drive.appdata tokens from Google Identity's authorization API; Core owns every Drive request |
| `features/print` | The campus print screen, as on iOS: "Print via campus printer" in the share sheet and the readers' print button open it on a PDF or picture (`CampusPrintActivity`); the person picks pages, copies, sides and colour, and Core verifies the student ID, keeps the chosen pages and sends it over LPD. `PrintGuideScreen` is the print tool's page: how to print, and a picker that opens the print screen. `CampusPrintSending` is a short foreground service that keeps the app awake while a print is sent, so HyperOS does not freeze it |
| `BackgroundWake.kt` | The WorkManager wake that runs Core's `backgroundWake` out of front |
| `features/tools` | 今日's tools: the up to four pinned in the title bar (kept on this device) and the panel with all of them: map, printing, campus Wi-Fi, the sign-in code |
| `features/*` | 今日 (the day's line, the class in progress, the next classes, new items, assignments, exams) · 時間割 (week picker, session marks, quarter .ics) · 授業 (wide windows) · ウェブ · 設定 (a row per setting with its value; more than one choice opens a page), course and assignment pages |
| `features/map` | The campus map: a MapLibre `MapView` over OpenFreeMap's base map (OpenStreetMap data; no key, no Google Play services) drawing Core's map page. Core owns the page (`campusMapOpen`, `campusMapSend`, `campusMapSearch`, `campusMapClose`), as on iOS: what is selected (one way in by stable id for taps, marks, search and course rooms), which building and floor the visible part of the map brings into focus, the card and its maps links (always Google Maps on Android, which has no Apple Maps; Core ignores the `mapsApp` setting there) and where the camera goes. `FloorPainter.kt` paints each scene by role in theme colours (one GeoJSON source and style layer per role, line widths in metres, marks at their published coordinates), reports the part of the map the controls leave visible and tells its own framings from the person's moves; `CampusMapState.kt` keeps the open page, the intents on their way to Core and what search finds; `CampusMapScreen.kt` lays out the map with its controls (`CampusMapControls.kt`, `CampusMapSearch.kt`, `CampusMapLevelPicker.kt`), the place's card at the bottom (`PlaceCard.kt`, `CampusMapCard.kt`) and what stands in for a map that is not there (`CampusMapNotices.kt`), and `CampusMapLocation.kt` handles position permission and lookup. Opened full screen from a course's rooms, 今日's classes, or 今日's map tool to browse; the blue dot is asked for when the person taps the position button. The browse button also opens the download screen on first use. The manual overview in `StackOverview.kt` draws the selected floor’s room plan at its height among the floor plates; the other floors fade, the picker switches floors in place, and tapping an exposed building footprint opens that building at street level. `yarn sdk:android` builds the SDK with the `campus-map` feature |
| `res/drawable/campus_map_*.xml` | The map's 14 amenity and entrance icons, converted from the iOS SVGs and tinted where drawn; `amenityDrawable` names each by Core's amenity key |
| `design/LmsContent.kt` | LMS text (`fromHtml`) and the material opener: Core downloads, a viewer app shows it through the `FileProvider` |
| `features/schoolstatus` | Core's sync snapshot in words: 今日's school mark with its state, the connection sheet, the banner |
| `app/isct/design/IsctTokens*.kt` | Tokens generated by `yarn design:tokens`; do not edit |

## Differences from iOS

- 今日's 課題 renders the cross-quarter Core task timeline (`AssignmentBoard.today`),
  the same groups desktop shows; すべて opens the full record
  (`AssignmentBoard.record`) with submitted work and hidden rows to restore.
- The campus print screen is an activity of its own, reached from the share
  sheet's "Print via campus printer" (iOS: an action extension) and the
  readers' print button. It does not list the printer in the system's print
  dialog: makers' dialogs differ (HyperOS lists only its built-in printers),
  and iOS has no print service an app can provide, so both phones print
  the same way.
- The campus map draws with MapLibre over OpenFreeMap's base map rather than
  MapKit over Apple's, asking for it through `api.isctcomp.app/basemap/`, which
  redirects to the provider; when it cannot be read the map keeps a plain
  background and Core's scene; footprints sit under the base map's labels and the
  floor above them, as on iOS. MapLibre paints the marks into its one
  surface, so `FloorMapView.kt` lays an unpainted box over each mark in view
  for TalkBack: it reads the mark's name and picks a room or an entrance as
  a tap does. The panel is Material's bottom sheet at the bottom on every
  window size (iOS moves it to the leading edge in a wide one), and a card
  folds to its header, its one other stop; the position button follows the
  person until they move the map, with no heading mode.
- A room picked by name (a course's room, a search result) opens in the view chosen in Settings → Map: its floor plan by default, or the overview. The overview button
  shows the whole building with the selected floor’s rooms and walls visible, including underground levels, street level and
  entrance floors. The picker changes floors in place. A tap on the active floor picks its room;
  the room picked stays highlighted either way the overview is switched. Leaving a building clears its selection; ordinary entry starts on
  the new building's street level.
- Logins stay on the device (Keystore); there is no iCloud Keychain to share
  them with the desktop app.
- A copied password, Matrix or code stays on the clipboard until Android empties
  it. iOS gives the copy an expiry and the desktop app clears it; Android has no
  expiry to set, and an app in the background cannot read the clipboard.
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

UI text follows `settings.locale` and comes from `resources/locales`. Each
language has an app catalog and three shared groups named `common`, `widget` and
`share`. Add a translation to the same group in English, Japanese and Chinese.
The app packages the catalogs directly as assets, including the widget text.
