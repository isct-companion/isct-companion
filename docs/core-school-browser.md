# School browser host contract

How a shell hosts school web views for Core. `app_infra::web_view` knows no
site: it has the ports a host implements, the record of open views and popups,
and the rule table below. The browser module in `app-school` fills it in with
`SchoolSite` and decides which of the school's addresses Core opens, which view
receives a command, who signs a view in and what the shell shows about a page.
A host is a browser engine adapter. It
reports what the engine knows, carries out what Core decides, and keeps no
rules of its own: no host list, no scheme exception list, no injected page
shim, no history of its own.

The same contract is exposed through `app-ffi` (`NativeBrowser`,
`BrowserEvents`) for iOS and Android, and implemented directly in Rust by the
desktop (`apps/desktop/src-tauri/src/school_browser_native.rs` with
`school_webkit/mod.rs` on macOS and `school_webview2/mod.rs` on Windows).

## Views, popups and pages

- A **view** is one resident web view per `SchoolSite`, created by
  `ensure(browser, initialUrl)`. Its session is the web page's alone.
  `app_school::session` signs in and reads over HTTP with sessions of its own,
  and only writes an identity into the view when a page needs one. The person's
  own sign-in supplies an identity from a dedicated sign-in view.
- A **popup** is a window a page opened. Core gives it a `BrowserId` of its
  own (the opener's site, a new generation) and registers it as a child of its
  opener, which may be the view or another popup. A popup lives and closes
  with its opener.
- A view's **store** holds its cookies and site data. Ordinary views and
  popups use the shared one, which outlives them; Core writes an identity into
  it and clears it, and never reads it. A view can have an isolated one instead:
  empty when the view is made, used by that view alone and gone when it is
  disposed. Core only reads that one.
- A **sign-in view** is one Core asks for when the person signs in by hand
  (`ensureApart(browser, initialUrl, over)`). Its store is isolated, and it
  stands in for the views of the sites
  `over` until it is disposed. Core reads
  the store (`apartCookies`) when the school accepted the person. The store
  is in memory on macOS, iOS and Windows, where each account's has a data
  directory of its own: InPrivate views of one directory share one store.
  Android's is a WebView profile per account, which is on disk, so the host
  empties it before and after; a WebView without profiles answers with an
  error, and the person signs in on the page itself.
- `BrowserId { site, generation }` names a view or popup generation.
  `PageId { browser, sequence }` names a page in it: the host increments
  `sequence` for every page it reports loaded or failed, and passes the last
  one with requests. Core drops reports of an older page or generation.
- Every report goes to `BrowserEvents`, and callbacks return promptly. A host
  never waits for its main thread from a Core worker, and Core never waits for
  a host callback.

## What a host reports

`BrowserEvents.navigation(NavigationRequest) -> NavigationDecision`, for every
frame navigation before it starts, main frame and subframes:

| Field         | Meaning                                                                                           |
| ------------- | ------------------------------------------------------------------------------------------------- |
| `page`        | The view or popup asking, with the last page it reported                                          |
| `url`         | The request URL, as the engine has it (`about:blank`, `blob:` and `data:` included)               |
| `mainFrame`   | Whether the main frame navigates                                                                  |
| `kind`        | `Link`, `FormSubmit`, `BackForward`, `Reload`, `FormResubmit { fromHistory }`, `Other`, `Unknown` |
| `userGesture` | Whether the person caused it, when the engine says                                                |

`FormResubmit` means the engine is about to send an earlier form again:
WebKit's `.formResubmitted`, Android's `onFormResubmission`. `fromHistory` is
true when it travels back or forward to a POST result, false when it reloads
one. WebKit uses the same type for both, so a WebKit host compares the back/
forward list's current item at decision time (WebKit has already moved it to
the target) with the item of the last committed page.

`BrowserEvents.newWindow(NewWindowRequest) -> NewWindowDecision`, for
`window.open`, `target=_blank` and forms posted to a named window: the opener
page, the first URL (`about:blank` for `window.open('')`), kind,
gesture, the window name when the engine exposes it, and the requested
`width`/`height`.

`loadFailed(page, cause, url, reason, detail)`, for a main-frame load that did
not finish, with a coarse `LoadFailure`: `Cancelled` (a newer load replaced
it, a policy decision cancelled it, it became a download), `Offline`,
`HostNotFound`, `Unreachable` (timeout, refused, connection lost), `Insecure`
(certificate or TLS), `Cleartext` (the engine refused plain HTTP), `Other`.
Report every failure, cancellations included; Core decides what is shown.
`detail` is the engine's text, for logs.

`historyChanged(browser, canGoBack, canGoForward)`, whether the engine's own
history of a view or popup can step back or forward from its page. Report it
when a page commits and when it finishes (WebKit `didCommit`/`didFinish`,
WebView2 `HistoryChanged`/`NavigationCompleted`, Android `doUpdateVisitedHistory`), and right after a popup is created. Until a
host reports it, a view or popup has nowhere to go.

`pageLoaded`, `titleChanged`, `stopped` as before. `closed(browser)` when a
view or popup is gone: its page called `window.close()` (WebKit
`webViewDidClose`, WebView2 `WindowCloseRequested`, Android `onCloseWindow`),
the person closed it, `dispose` was carried out, or it could not be created.

`becameDownload(page, hadPage, disposition)`, when a navigation of a view or
popup becomes a download (WebKit `navigationResponse:didBecomeDownload:` and
`navigationAction:didBecomeDownload:`; Android `DownloadListener`; WebView2
`DownloadStarting`). `hadPage` says whether that view had committed a page
before; a popup opened for the file has not. `disposition` is `Shown` for a
file the host fetches and then displays (a PDF sent as an attachment) and
`Saved` for one written to the device. A shown file is displayed in the view
whose navigation it was, never in the engine's "originating" view: WebKit's
`WKDownload.webView` is the opener for a popup that has not committed a page.
A host keeps a closed popup's download running until the file is written.

Popups appear inside the web pane over their opener, on every host, so the
app's toolbar (address, Back, Forward, Reload, Close window) acts on the
frontmost popup, on every surface that shows the view.

A popup is a sibling of its site's view, never a subview of a web
view: the host adds it to the view's superview (container, layout) above the
view and the site's earlier popups, in opening order, with the view's frame,
and moves, resizes, shows and hides it with the view. WebKit answers a drag
at the outermost web view under the pointer: on macOS WKWebView overrides
AppKit's drag hit test (`_hitTest:dragTypes:`) to return itself for any
point in its frame without descending into subviews, so a popup inside it
would never receive a file dragged onto it, and the page underneath would.
Clicks would still work, since the ordinary `hitTest:` descends, which is why
this is easy to miss. macOS keeps popups in the main view's superview
(`school_webkit/mod.rs` `arrange_popups`), iOS in the container holding the view
(`arrangePopups`), Android in the host's `FrameLayout`.

## What Core decides

`NavigationDecision`:

- `Allow`.
- `External { url }`: cancel, and open `url` in the system browser.
- `Deny { reason }`: cancel. Every denial is logged with scheme and host only.
- `SkipEntry`: cancel this back/forward resubmission, then, once the engine
  has put its list back, step one entry past the target in the same direction
  (WebKit: `go(to: list.item(at: ±2))` relative to the origin), so the old
  form is never sent and history stays whole.

`NewWindowDecision`:

- `Popup { browser }`: build the window from the engine's own request and
  configuration (WebKit: return a web view made with the configuration
  `createWebViewWith` passed; Android: hand a real WebView to the
  `WebViewTransport`; WebView2: `NewWindow` in the opener's environment), so a
  posted form and `window.opener` survive. Report everything in it under
  `browser`.
- `External { url }`, `Deny { reason }` as above. WebKit's denial gives the
  page `null`; WebView2 gives it a dummy window.

### The rule table

A popup follows its site’s presentation. Hidden pages can finish loading.

| Request                                                              | Foreground                                                          | Hidden              |
| -------------------------------------------------------------------- | ------------------------------------------------------------------- | ------------------- |
| `about:blank`, `about:srcdoc`, `blob:`; `data:` below the main frame | Allow                                                               | Allow               |
| `data:` in the main frame, `file:`, `javascript:`, other schemes     | Deny `scheme`                                                       | Deny `scheme`       |
| User name or password in the URL                                     | Deny `credentials`                                                  | Deny `credentials`  |
| HTTPS                                                                | Allow                                                               | Allow               |
| Plain HTTP, main frame, by a link, form, gesture or `Unknown`        | External                                                            | Deny `background`   |
| Plain HTTP otherwise                                                 | Deny `cleartext`, shown as a notice                                 | Deny `cleartext`    |
| `FormResubmit`, reload, main frame                                   | Deny `resubmission`; Core loads the URL with GET and shows a notice | the same, no notice |
| `FormResubmit`, back/forward, main frame                             | SkipEntry                                                           | SkipEntry           |
| `FormResubmit`, subframe                                             | Deny `resubmission`                                                 | Deny `resubmission` |
| New window, HTTPS or local document                                  | Popup (at most 8 per view)                                          | Deny `background`   |
| New window, plain HTTP                                               | as navigation                                                       | Deny `background`   |

A person's new POST (a button, a form, `__doPostBack`) is always allowed:
教務Web pages, paging included, are postbacks. Only the engine resending an
old form is stopped: a page's own reload of a POST result
(`location.reload()`), or Back and Forward onto one. The app's Reload never
reaches these rows, since it never asks the engine to reload (Commands below).
Nothing relaxes App Transport Security or Android's
cleartext rule; plain HTTP files open in the system browser.

The adapter sites are `SchoolSite::for_url`; the identity providers are
`SchoolAuthProfile::for_auth_host` (`automation_target`). There is no other
host list. What may be written to disk as a restore record, or compared as a
page identity, is `restore_record`: an automation target without fragment and
with only bounded identifying query parameters.

Files: on iOS and Android only the site in front saves files, whichever of
its pages handed the transfer over; any other transfer stops at the host. On
the desktop a download must pass `download_permitted`; macOS saves it in
Downloads, Windows where the person chose in WebView2's Save As dialog
(Downloads when WebView2 asks nothing). A popup with no committed page whose load became a
`Saved` download has nothing to show, so Core closes it (`dispose`), as a
browser closes an empty download tab; a `Shown` file, or a popup that already
had a page, stays.

### Commands

`dispatch(BrowserCommand)` with `Navigate { url }`, `GoBack`, `GoForward`,
`Evaluate { script }`, and the restricted `EvaluateOnPage { page, script }`. Back and
Forward are the engine's own history; Core keeps only what the host reported
about it (`historyChanged`), never entries of its own. There is no reload
command: the engine's reload of a POST result would send its form again.
`dispose(browser)` closes a view or popup; Core
disposes a view's popups before the view.

A hand-in uses the same restricted command: on the assignment's edit page
Core evaluates `crates/app-school/assets/assignment-upload.js` to read the
page's draft item id, uploads the files over the LMS token into that draft
area, and runs the script again (plain `Evaluate`) to show the outcome and
fetch the file list in place; the person saves the form. Core refuses no file
for the assignment's rules: the page shows the LMS's own refusal, or a warning
when the files are over the assignment's count or size limit, which the LMS
applies on save without a word. Each upload opens the page at an address of
its own, so a page left open earlier never takes it. Another document in the
view, the person leaving the LMS page, the view closing, or a cancel ends the
upload, and the page says it did not finish.

OTP enrollment on every platform shares Core's state machine and
`crates/app-school/assets/otp-enrollment.js`. Settings consent starts
`openSchool(site, surface, OtpSetup(username))`; the school sign-in stays manual,
in a sign-in view. Before
executing `EvaluateOnPage` on the UI thread, the host checks that the exact
main document is current, finished loading and visible in the foreground,
then calls `pageScriptAllowed(page, actionId, url)`. It sends the script's
string result directly to `pageScriptResult(page, actionId, result)`, or
`null` on rejection or evaluation failure. Android unwraps the JSON string
returned by `evaluateJavascript`; WebKit already returns a string. Neither
scripts nor results are logged or sent through a page-accessible app bridge.
Core publishes credential-free `SchoolWebPage.otp`; the shell displays its
stage and forwards stop and retry-save intents. The one consent is the
shell's warning before it starts enrollment, given whatever the school has:
an existing authenticator at school is then replaced without asking again.

The app's commands act on the page in front: the last popup open over the
view, the view itself otherwise.

| App command        | What Core does                                                                                                                                                                                        |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Address bar, Retry | `Navigate` the page in front, as a browser loads a typed address in the window it was typed in; claims nothing, and answers `false` for a site not in front, which the surface then `open`s as itself |
| Back               | A popup at the start of its history closes; a view with no step back: nothing; otherwise `GoBack`                                                                                                     |
| Forward            | No step forward: nothing; otherwise `GoForward`                                                                                                                                                       |
| Reload             | `Navigate` the page in front to its last school page, on every host (below)                                                                                                                           |
| Close window       | Closes the popup in front and every popup it opened                                                                                                                                                   |
| `open(site, …)`    | See below                                                                                                                                                                                             |

Closing a popup at the start of its history is what Safari and Chrome do for
a tab a page opened.

Reload opens, with a GET, the last page of the view or popup in front that
arrived and is not on an identity provider or a sign-in route, in
restore-record form, however it was reached: a page a form produced is opened
by its address, so no form is ever sent again and no notice is needed. Until
such a page arrived it opens the site's start page. On a known sign-in page of
a site with an account it starts a web operation instead (below), which signs
in first and then opens that same page.

## Surfaces and entries

The desktop Web page, each LMS reader, each mobile web tab instance and each
pushed course or assignment page has its own surface ID. Core claims the
foreground for `open(site, surface, entry)`. Only the presenting surface's
`leave(surface)` releases it; the desktop's `hide_school_web` (a native
route takes the window) is `leave_screen()`, which releases any claim. The
host applies `present(front)` to its resident view and popups. Mobile hosts detach them from the window and keep
the objects.

- `Resume`: the view as it is, popups and a form in progress included; the
  restored or start page when the view has none.
- `Go(url)`: an app link. Core closes every popup over the view and
  navigates the view to `url`, even when it shows that address already.
- `Return(url)`: a surface showing the view again (a confirmation covered the
  LMS reader; the person looked at Today and came back). If it is still the
  presenter, this is `Resume`, even if the person has since moved the view
  elsewhere; if another surface showed the view in between, it is `Go(url)`.
  Core does not compare URLs.

A web tab resumes when selected. Re-selecting the current site opens its
start page with `Go`, on every platform: a sign-out leaves the LMS view on
the Science Tokyo Portal, which Reload would reopen. Reload is its own button.
A reader returns to its activity with `Return(url)`.

Popups stay when a surface leaves: they are part of the view, so a 教務Web
dialog filled halfway is still there when the person comes back.

## What the app shows

Every surface renders one read model, the page the person sees of a site:

```text
SchoolWebPage {
  site, revision,          // revision grows with every change, across sites
  url: string | null,      // the page in front; null until the view has one
  popups: number,          // popups open over the view
  back:    boolean,
  forward: boolean,
  notice:  { url: string | null, reason: LoadFailure } | null,
}
```

`back` is true when the host reported a step back, or when the page in front
is a popup (Back closes it); false otherwise, and the app disables the button
and Core sends nothing. `forward` is the same without the popup rule.

`notice` is a failed load of the page in front, bound to that view or popup
and to the page sequence of the failure. It is set for a main-frame load the
person sees fail (not cancellations, not hidden views) and for plain HTTP the
rule table refused, and replaced by a later failure. It is cleared when that
view or popup reports a later page, when Core sends it a navigation
(`Navigate`, `GoBack`, `GoForward`: Retry, Reload, the address bar, an app
link), and when it closes. A popup's notice shows while the popup is in front;
the view's own shows again once the popup closes. The app shows it next to the
address with Retry (not for plain HTTP) and Open in browser. Because it lives
in the page, a failure is still shown after the person switches surfaces.

Core publishes the page as `school-web-page` (the page itself as payload)
whenever it changes, for the site the person is looking at; when a site comes
on screen, its page is published if it changed while off screen. The snapshot
is `page(site)` (desktop command `school_web_page`, FFI `schoolWebPage`). A
surface subscribes first, waits until the subscription is in place, then reads
the snapshot, and keeps whichever of the snapshot and the events has the
highest revision. A revision tells newer from older but cannot recover an
event nobody heard, so the order matters: on the desktop
`onSchoolWebPage` resolves only once Tauri's `listen` is registered
(`features/school-web`'s `useSchoolWebPage`), and the mobile shells read the
snapshot after their event stream is running.

`school-web-notice` `{ site, kind: "reopened", url }` stays a one-time event:
a page's own reload would have resent a form, so the page was opened again
with GET. The
app shows it for a few seconds; a surface that misses it loses nothing.

## Signing a view in (web operations)

Core signs a school view in when an App link opens a new target (`Go`, a
`Return` taken as one, a view's first page), on the App's Reload while the
page in front is a known identity-provider sign-in page, and by itself when
the page in front reaches that sign-in page or comes back on it. By itself it
does so once; the person's own navigation, an App action or a newer identity
(they signed in again in Settings) allows another (`Visit::recovers` in
`engine/operation.rs`).

An operation has an id, its view (or the popup in front, for Reload), the
account and web-store generations it began in, and one deadline; a new
navigation, closing the view or an account change supersede it, and repeated
Reloads join it. It gets the identity ready (a fresh verified one as it is, an
unverified or aging one verified by one bounded SSO, a sign-in only when there
is none), writes it through `SchoolSessions::seed` in `app-school` (verified
generations of a usable account only), then opens the target. If the page
still lands on the sign-in page and the operation has not signed in yet, it
signs in once, writes and opens again; otherwise it stops. A site without a
session of its own can land elsewhere (`policy::signed_out_site`: TSUBAME on
`/ptl/`, 教務Web on GetAccess's resource list with a `ReturnUrl`); the
operation then goes through the site's entry page, which makes that session,
and opens the target again. The network,
maintenance and store failures never send a password; Reload goes through a
pause after a failure but never through a refusal. Reload's operation opens
the same page a Reload elsewhere would: the visit's last page, with a GET,
else the site's entry (`SchoolSite::start_url`), on every host.

While it signs in, the page's `access` is `signing-in`: the host covers the
view (`Browser::cover`) and the surface offers "Cancel, I'll sign in
myself"; the view comes back only once a write already handed to the
platform ended. A write still queued when the operation stops is dropped at
its turn. A write the platform was handed is the view's fact, not the
operation's: the next operation waits for it and a navigation sent meanwhile
is held. An App link's own write leaves its page in view; a write begun under
a cover keeps the view covered, and one that has not answered within
`WEB_STORE_LIMIT` keeps it covered with `access` `problem` `storage` until it
ends. Only Core's exit does not wait for it. Where it stopped, `access` is `problem` (`unreachable`, `rejected`,
`storage`, `still-sign-in`) until the view shows another page.

Nothing is injected into a school page to show these.

## Page dialogs and printing

Core chooses the foreground school page. Leaving its surface hides the view
and its popups; returning reuses them. A page dialog must leave the current
screen usable while its school page is hidden.

Windows uses WebView2's default script dialogs. A pending confirmation can
reappear with its page. On Android the default dialog belongs to the Activity,
so the host lets WebView handle foreground requests and answers hidden ones
immediately (Cancel, or Leave for `beforeunload`). On macOS and iOS the
`WKUIDelegate` supplies the alert, confirmation and text input panels for
the visible page.

On macOS `window.print()` opens the system print panel for the foreground
view. Android prints the visible page through the app's page menu and
`PrintManager`; its WebView has no hook for `window.print()`.

A file input (`<input type=file>`) chooses files only for the page in front of
the view on screen, in a main view and a popup alike; anything else chooses
nothing:

- macOS: without the UI delegate's
  `webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:`,
  WebKit treats the request as Cancel, and a popup has no wry delegate under
  it. So the host's `SchoolUiDelegate` implements it itself, for main views
  and popups in one code path (wry's version is no longer reached). The
  completion handler is held by an answer-once guard that answers Cancel when
  dropped, because WebKit requires it to be called exactly once. It answers
  Cancel at once unless the view is the foreground site's page in front and
  its window is visible. Otherwise `NSOpenPanel` opens as a sheet on that
  window, choosing files, with multiple selection and directories as
  `WKOpenPanelParameters` asks. When the view is hidden, its popup closes,
  the view is disposed or the app quits, the host ends the sheet and answers
  Cancel. The sheet's handler holds the web view weakly and answers Cancel if
  it is gone or detached. A page that closes its own popup while the panel is
  open is covered by the same path.
- iOS: WebKit shows its own document picker; no delegate is involved.
- Android: `onShowFileChooser` launches `ACTION_GET_CONTENT` and answers the
  callback once, with nothing when the activity is cancelled.
  Android WebView adds its own windows for a `<select>` list or a date picker
  with the context the view was built on, so the host builds views over the
  activity in front (through a `MutableContextWrapper`, since views outlive it):
  over the application context those windows have no token and never open.
  School pages get no app script: Tauri injects
  every plugin's page script into every webview, so a desktop plugin must not
  have one.

## Platform status

| Host                               | Facts                                                                                   | History  | Popups                                                    | Drag and drop            | Print, dialogs                                                                    |
| ---------------------------------- | --------------------------------------------------------------------------------------- | -------- | --------------------------------------------------------- | ------------------------ | --------------------------------------------------------------------------------- |
| macOS (`school_webkit/mod.rs`)     | Full                                                                                    | Reported | Inline, siblings of the view                              | Views and popups         | Done; file panel as above                                                         |
| Windows (`school_webview2/mod.rs`) | URL, frame, gesture, redirect, reload, back/forward; no link/form or POST facts         | Reported | `NewWindow`, inline, child webviews of the main window    | WebView2's own, per view | Dialogs as macOS; print and file inputs WebView2's own                            |
| iOS (`SchoolBrowserHost.swift`)    | Full but gesture                                                                        | Reported | Inline, siblings of the view                              | Views and popups (iPad)  | Done                                                                              |
| Android (`SchoolBrowserHost.kt`)   | URL, frame, gesture, redirect; `onFormResubmission`; `ERR_CACHE_MISS` as a load failure | Reported | `WebViewTransport`, inline, siblings in the `FrameLayout` | WebView's own            | Dialogs and file inputs done; print from the page menu (no `window.print()` hook) |

macOS popups are views of their own (`WKWebView` subclass in
`school_webkit/mod.rs`) with the capabilities of a main view: the file panel
above, file drops (they are siblings of the view), the opener's page zoom
when created and the app's zoom afterwards, and no keyboard focus while
hidden. The host logs when a popup opens, when a navigation becomes a
download, when a drag enters a popup and when a popup closes, with the site
and host only, never a path or query.

Windows popups are Tauri child webviews of the main window, created in the
opener's WebView2 environment and handed to `NewWindowRequested` as its
`NewWindow` (Tauri's own `NewWindowResponse::Create` only takes a window).
WebView2 puts each new one on top, so opening order is stacking order; they
take the view's bounds, visibility, zoom and cover. WebView2 names neither a
navigation's method nor whether a link or a form started it: new documents
are `Unknown`, so a host can never report `FormResubmit`. F5 and Ctrl+R in a
school view are the app's Reload (a GET), and a page's own reload of a POST
result gets WebView2's confirmation before it is sent again. A Ctrl- or
middle-clicked link arrives as a new window with nothing telling it apart,
so it opens as a popup rather than `elsewhere`.

Android never resends a form from history: back or forward to an uncached
POST result fails with `ERR_CACHE_MISS`, reported as `Other`, and the
notice's reopen loads that entry's address with a GET, as Retry does on iOS.
`onCreateWindow` names no URL, so a popup is requested as
`about:blank` and its first navigation is decided from inside it; a popup
whose first page went to the system browser or was refused is closed.

Android WebView displays no PDF and cannot finish a download itself, so every
file a school page hands over reaches its `DownloadListener`, reported as
`becameDownload` with `Saved`, and goes to Core (`save_school_file`). School
hosts are reached only through a WebView or Core
(`constraint/school-network-two-stacks`), never the system `DownloadManager`.
Core fetches the file with the WebView's cookies and platform TLS verification,
from school-domain HTTPS hosts
only (`school_file_url`, checked on every redirect hop; a redirect to an
identity provider is a lost session), streams it to a `.part` file in the
shell's staging folder and publishes it under the name Core reads from
`Content-Disposition` (`inline` included, `filename*` first) or the URL and
type. The shell moves it into Downloads through MediaStore and shows a
toast. A file on another host opens in the system browser. The transfer
runs in the app's process, so it outlives a popup Core closes but not the
app being killed. Only a site on screen saves files; WebView gives no
request body, so a file that answered a POST is fetched again with GET, and
`blob:` or `data:` files are not saved.

The iOS and Windows hosts report `becameDownload` as `Saved`: they write
every file and show it outside the web view.
