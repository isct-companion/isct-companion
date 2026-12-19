# iOS app

SwiftUI shell over the Rust core (the `app-core` facade through the Swift SDK in
`bindings/swift`). The shell renders Core read models, forwards intents and
implements the platform ports; it keeps no business state of its own. Design:
the `approach/mobile-*` decisions in slotledger (`npx slotledger status`).

## Build and run

```bash
ISCT_SDK_PROFILE=dev node scripts/bindings/build-ios.mjs --simulator-only
```

```bash
xcodegen generate --spec apps/ios/project.yml
```

Set `CARGO_TARGET_DIR` to a directory shared between worktrees (for example
`~/.cache/isct-target`) and the SDK build reuses the compiled dependency
graph instead of rebuilding it per checkout; the XCFramework and generated
Swift still land under that directory's `native-sdk/`.

Then open `apps/ios/IsctCompanion.xcodeproj` (generated, not committed) and run
the `IsctCompanion` scheme. `--simulator-only` builds the slice for the host's
simulator (x86_64 on Intel Macs, arm64 on Apple silicon); `--device-only`
builds just the iPhone slice for installing on a phone.

A free Personal Team cannot sign the iCloud container, and `CKContainer`
traps at launch without it. Such a build passes an entitlements file with only
`keychain-access-groups` as `CODE_SIGN_ENTITLEMENTS` and adds `ISCT_NO_ICLOUD`
to `SWIFT_ACTIVE_COMPILATION_CONDITIONS`, which opens the session without
iCloud backup. That entitlements file also drops the App Group
`group.app.isctcompanion`, which belongs to team `FB7AL944GK`: the share
extension then cannot save to the inbox and its assignment list stays empty.
Use a build signed by that team to try shared inbox and widget data on a
device. The release workflow uses the App Store profile in
`IOS_WIDGETS_MOBILE_PROVISION` for the `app.isctcompanion.widgetkit` extension.
It must grant `group.app.isctcompanion`, the same App Group as the host.
OCR is unavailable on the Intel simulator.

Every bundle id, the App Group and the keychain group derive from the build
setting `ISCT_APP_ID` (`app.isctcompanion`), so a build signed by another
team passes its own id once on the command line. The `Demo` configuration is
the website screenshot app `app.isctcompanion.demo` over an SDK built with
`--demo`, with no iCloud and no App Group; a build phase refuses a demo SDK
under any id not ending in `.demo`, and the other way round. Commands are in
[docs/screenshots/README.md](../../docs/screenshots/README.md).

## Layout

| Path | Content |
|---|---|
| `IsctCompanion/Core/AppModel.swift` | Owns the `Session`: subscription, read models (`today`, `assignmentBoard`, `timetableWeeks`, `courseDetail`), intents and lifecycle facts |
| `IsctCompanion/Core/AppModel*.swift` | Campus map, hand-in, cloud backup and school account adapters for the same session |
| `IsctCompanion/Core/SchoolBrowserHost.swift` | `NativeBrowser`: one resident WKWebView per school site, driven by Core |
| `IsctCompanion/Core/WebRouter.swift` | The web tab and pushed school pages, each its own surface: `openSchool(site, surface, entry)` claims Core's foreground, `leaveSchool(surface)` releases it |
| `IsctCompanion/Core/KeychainVault.swift` | `NativeVault`; item names come from Core's `vaultItem`, shared with the Mac app through iCloud Keychain |
| `IsctCompanion/Core/NotificationScheduler.swift` | Reports system permission and pending requests, then applies Core's reminder plan through `UNUserNotificationCenter` |
| `IsctCompanion/Features/*` | 今日 (class stack and outstanding assignments) · 時間割 · ウェブ · 設定, course detail |
| `IsctCompanion/Features/Map` | The campus map: an `MKMapView` drawing Core's map page. Core owns the page (`campusMapOpen`, `campusMapSend`, `campusMapSearch`, `campusMapClose`): the room string's targets, what is selected (one way in by stable id for taps, marks, search and course rooms), which building and floor the visible part of the map brings into focus, the card and its Maps links (Apple or Google, the `mapsApp` setting), and where the camera goes; each answer is a scene the screen draws by role in theme colours. The screen reports the part of the map its search bar, card and level picker leave visible, and tells its own camera moves from the person's by its framing lifecycle. Opened full screen from a course's rooms, 今日's next class, or 今日's map button to browse; no route, the blue dot is MapKit's own, asked for when the person taps the position button (when in use only). The data is Isct-Data's `campus-map/v3`, which Core downloads and keeps; the browse button can open the download screen before a file is stored. The overview draws the selected floor’s rooms, labels and linework at its height among the floor plates, with street and entrance levels marked; a room picked by name (a course's room, a search result) opens in it when Settings → Map says so, and in its floor plan by default. Other floors fade behind the active plan. The picker changes floors in place, and tapping an exposed building footprint opens that building at street level. Tapping a room on that floor or activating its label opens its card; switching the overview either way keeps the selection highlighted. `StackCamera.swift` fits the whole building, and `StackOverlay.swift` projects the plates as the camera moves. `yarn sdk:ios` builds the SDK with the `campus-map` feature |
| `IsctCompanion/Resources/Assets.xcassets/CampusMap` | The map's 14 amenity and entrance icons (SVG, template), drawn 28 pt; each amenity's asset is named by Core's amenity key, as is its `campusMap.amenity.<key>` text |
| `IsctCompanion/Design/Generated` | Tokens generated by `yarn design:tokens`; do not edit |

## Not yet

Open items are in the slotledger task `ios-open-items`.

UI strings are keyed by namespaced message keys (`settings.reset.caches.title`)
and read at runtime from the desktop's `resources/locales` catalogs
(`Design/Localization.swift`), so the language follows `settings.locale` rather
than the phone's. `en.json` holds every key with its English copy; a test in
`apps/desktop/tests` checks that each key used here exists.
