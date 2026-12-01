# LMS Web tab load latency

## Findings on November 30, 2026

On an Intel Mac running macOS 15.8.1 and IsctCompanion 1.4.1, the first LMS
Web tab open in that app session took **28.574 s**. The app displayed the
sign-in cover for **19.967 s**. The longest interval, **16.043 s**, started
after Core had signed in and dispatched the second navigation. Desktop hides
the actual school WebView until Core receives the page-finished event. The
latency inside that final navigation is still unresolved.

The local Settings export `IsctCompanion-Web-RCA-20261130.txt` had 102 entries.
Operation 3 ran from 23:11:29.770 to 23:11:58.344 JST and operation 6 from
23:13:28.001 to 23:13:30.457 JST. The table uses the unrounded log timestamps.
Both opens used the site selector's configured LMS homepage
(`https://lms.s.isct.ac.jp/2025/`) on the same running app and network,
without clearing website data.
The app had been running for about 107 minutes before operation 3. Operation 6
started 89.658 s after operation 3 ended. Selecting LMS again explicitly opens
its home in the resident view. Returning to an existing presenter can instead
reveal the page already there.

| From → to | First LMS open | What the app recorded |
|---|---:|---|
| Open intent → native sign-in cover | 8.607 s | Dispatched the first navigation after 1 ms and mounted the LMS WebView after 75 ms. The browser reached the school's sign-in boundary. |
| Cover → identity verdict | 0.835 s | Four GETs. The saved Science identity was expired. |
| Verdict → full sign-in starts | 0.048 s | Core admitted a credential attempt. |
| Full sign-in starts → verified | 2.982 s | Nine GETs and three POSTs, including one password, one TOTP and the SAML hand-off. |
| Verified → target dispatched again | 0.059 s | The verified identity was delivered to the school WebView. |
| Second dispatch → uncover | 16.043 s | Desktop reported the navigation finished and gave the native page back. |
| **Total** | **28.574 s** | Two native navigations. No logged retry, timeout or HTTP failure in this operation. |
| **Second LMS open** | **2.456 s** | One native navigation, zero Core authentication requests and no sign-in cover. |

About 80% of the **cover** interval followed the second dispatch. The two native
navigation intervals accounted for about 86% of the **total**. Native navigation
includes redirects and time in the school/browser. Neither percentage estimates
a speedup. Opening the Web tab also restored Library before the user selected
LMS. That separate operation overlapped the first visit and ended 44.680 s
after it started. The release log has no main-document commit, paint or resource
waterfall with which to distinguish the effects of that overlap.

### Other observations

- The complete iPhone 1.3.3 export on November 16 shows another LMS recovery.
  It took 4.069 s. The saved identity passed SSO in 1.193 s with five HTTP
  requests and no password or TOTP. After that check the WebView received the
  target a second time and took another 1.735 s to finish.
- In the November 13 Windows 1.3.3 export, the Science and Tokyo Tech portal
  opens took 2.295 s and 2.157 s. Their covers lasted 1.573 s and 1.272 s.
  Tokyo Mail took 1.805 s with one browser open and zero Core requests. These
  are other sites, useful for comparing the different paths.
- A separate macOS WKWebView with an empty, nonpersistent website store opened
  the real LMS selector URL. The first visit followed three redirects to the
  official sign-in page. The main document committed at 0.646 s and finished
  at 0.993 s. A repeat on that view produced 0.338 s and 0.589 s. This measures
  the anonymous sign-in document. The authenticated LMS dashboard may behave
  differently.
- A separate cross-process cookie-lifetime probe lost its persistent positive
  control. It supplies no evidence about the school's session lifetime. The
  five-minute value in Core is the recency threshold for a verified identity.
  It does not specify a school session expiry or trigger a periodic login.

## Instrumented Mac run on December 1, 2026

The same Intel Mac on macOS 15.8.1 ran the signed development build
`1.4.1-dev.20261201092124+g8a19635` with `dev-web-diagnostics`. The local
desktop MCP opened the configured LMS home twice in the same process. The
development app used its own existing school account and website store.
Neither operation cleared website data or forced a sign-out.

The application log recorded LMS expiry at 18:24:19.363 JST, Science sign-in
starting at 18:24:20.123, and the LMS session ready at 18:24:24.781. Background
recovery took **5.419 s** from expiry detection to ready. The first foreground
open arrived **3.500 s later**. Both operations wrote the available identity,
reached a school document and ended with the native view shown. Neither
displayed the sign-in cover. The repeat began 11.913 s after the first ended.

| Measurement | First open, op 1 | Repeat, op 3 |
|---|---:|---:|
| MCP open queued (JST) | 18:24:28.282 | 18:24:43.778 |
| Queued → presenter started | 351 ms | 112 ms |
| Presenter started → target navigation dispatched | 46 ms | 3 ms |
| Dispatch → Core operation ended | 3,187 ms | 545 ms |
| **Queued → ended** | **3,584 ms** | **660 ms** |
| Finished document sequence in native view generation 1 | 2 (handoff), 4 (school) | 6 (school) |
| Final document request start → first response byte | 413 ms | 228 ms |
| Final document response body complete | 855 ms | 293 ms |
| First contentful paint | 1,347 ms | 428 ms |
| DOMContentLoaded | 2,196 ms | 504 ms |
| Window load complete | 2,390 ms | 514 ms |
| Buffered resources / longest observed duration | 22 / 673 ms (same-origin script) | 20 / 0 ms (rounded) |

Document milestones are relative to the final document's navigation start;
they overlap the operation intervals. Each timing sample matched the native
finish by view generation and document sequence. Both documents reported
visible at sampling. On the first visit, paint preceded full load by 1,043 ms.
The longest resource alone does not establish what delayed paint.

Of the 2,924 ms difference between these opens, 2,642 ms was in native
navigation after dispatch. The first visit also completed a handoff document.
These timings characterize a foreground open after background identity
recovery. The November 30 slow open recovered its identity *during* the
foreground operation; its 16.043 s final navigation still has no matching
document timing sample. Capture the next naturally slow covered visit in this
development app before choosing between earlier cover release and improving
the page or redirect path.

### Opening LMS immediately after a process restart

On the same Mac at 18:37 JST, the development app quit normally and restarted
with its existing storage. MCP requested LMS home 1.540 s after the application
startup log, as soon as the listener became available. The foreground operation
took **6.143 s** and displayed the sign-in cover for **3.714 s**. The previous
run had already established a valid Science identity. This time the WebView
reached the sign-in page and Core verified the saved identity.

| Interval in operation 1 of the new process | Duration |
|---|---:|
| MCP accepted open → presenter started | 1.806 s |
| Presenter started → sign-in cover requested | 0.617 s |
| Cover requested → identity written and navigation dispatched again | 1.593 s |
| Second dispatch → native LMS view shown and operation ended | 2.127 s |

The second navigation completed a handoff document before the final school
document. On that final document, request start to first byte took 364 ms.
Body completion, first contentful paint and window load occurred at 710,
1,011 and 1,456 ms from its own navigation start. The native finish triggered
cover removal 1 ms later, then the view became visible another 6 ms later.
WebKit reported the document hidden at sampling. Its paint milestone preceded
window load by 445 ms; that is a rendering measurement inside the hidden view.
The 1.806 s queue reflects a request accepted during application startup,
before the presenter started. A click in an already interactive Web tab
needs its own measurement. This captured the covered path with a valid
identity; the older 28.574 s visit also required a full credential sign-in.

### Manual LMS home open after clearing website and session data

On the same running development app, the Settings reset closed the LMS view,
cleared school websites and reported the sessions reset at 18:38:35.462 JST.
Background Science sign-in ran from 18:38:35.582 to its success log at
18:38:38.625. The user opened LMS home at 18:38:38.722, 97 ms after that log.
Operation 6 ended at 18:38:42.616 with the new native view visible. The
earlier manual home open before the reset (operation 4) had taken 668 ms.

| Interval in the post-reset manual visit | Duration |
|---|---:|
| Open intent → sign-in cover requested | 1,023 ms |
| Cover requested → identity ready | 33 ms |
| Identity ready → identity written and target dispatched | 6 ms |
| Second dispatch → native LMS view shown | 2,833 ms |
| **Open intent → native LMS view shown** | **3,895 ms** |

The first navigation reached a completed sign-in document. No successful web
identity write was recorded before it. During recovery, identity preparation
itself took 1 ms. The second navigation went through a handoff and reached
the school document. The sign-in cover lasted 2,869 ms. The foreground did
not submit credentials a second time.

The final document returned its first byte 464 ms after request start and
finished receiving the body at 560 ms from document navigation start.
WebKit recorded first contentful paint at 1,094 ms, DOMContentLoaded at
1,431 ms and full load at 2,204 ms. It reported the document hidden at
sampling. Full load trailed paint by **1,110 ms**, and DOMContentLoaded by
**773 ms**. The host showed the page 4 ms after the native document-finished
event. The 22 buffered resources included a same-origin script taking 281 ms;
these timings do not identify a single blocking resource.

Earlier presentation has a measurable opportunity here. Compare time to
visible, usable LMS content when releasing the cover on a confirmed target
document ready for display. Preserve cover ownership across sign-in and
handoff documents. Changing only the post-authentication message can make the
2.833 s second navigation clearer, but does not advance presentation.

The first trip to sign-in is a separate opportunity. Core already tries to
seed the WebView before navigating when a fresh identity is writable.
Background sign-in logs success before finishing local credential and session
storage work, and an active sign-in can keep the identity unavailable to the
WebView. This trace does not report the first seed decision or its result.
The one-off experiment below captured that decision in a new post-reset visit. [Early write and recovery](../../crates/app-core/src/school_browser/engine/operation.rs)
· [Web identity availability](../../crates/app-core/src/school_session/mod.rs)
· [Sign-in completion](../../crates/app-core/src/school_session/identity.rs)

### One-off test of the first identity write after reset

On December 1 at 18:50 JST the same development app ran the Settings
school-cache reset once, with website sign-out on and download removal off.
The MCP client requested LMS home as soon as the existing Science sign-in
success message appeared. This deliberately sampled the boundary between
successful school authentication and the end of the local sign-in operation.

| JST | Observation |
|---|---|
| 18:50:19.131 | Website clearing and session reset had finished. |
| 18:50:22.061 | Core recorded that the school accepted the Science identity. |
| 18:50:22.070 | MCP queued LMS home (operation 4). |
| 18:50:22.116 | Core found a recently verified identity. Account state was still `SigningIn`, so the first navigation proceeded without attempting a WebView identity write. |
| 18:50:22.124 | The local Science sign-in operation finished. |
| 18:50:22.870 | After reaching the sign-in page, Core found the recent identity with account state `Normal` and admitted the write. |
| 18:50:22.899 | Write succeeded and Core dispatched the LMS target again. |
| 18:50:29.177 | The native LMS page was visible. |

The local eligibility check missed sign-in completion by **8 ms**. The first
dispatch to preparation after the sign-in landing took **754 ms** on the
operation clock. This reproduces a specific reason for the extra trip after a
reset. The original manual visit had no first-write decision trace, and this
deliberately timed run does not establish how often clicks encounter the window.
For comparison, on ordinary restart at 18:49 the same probe found **no recent
verified identity** on the first check; that is a different reason for skipping
the initial write.

This visit took **7.107 s** from MCP acceptance, including **6.278 s** after the
second dispatch. The native handoff document alone took **4.435 s** from its
start callback to finish, about 71% of that second interval. The final LMS
document reported first paint at 1.007 s and load at 1.479 s from its own
navigation start. The handoff measurement localizes the wait to an intermediate
document; it does not separate server, network and browser time within it.
Treating the first-write window alone would leave the longer handoff unchanged
in this sample if the school's path and latency remained the same.

The temporary identity-decision traces and the one-shot reset invocation were
removed after this measurement. The existing development-only navigation
timings supplied the handoff and final-page measurements.

## Where the wait comes from

All shells take the sign-in cover from Core. An app link first opens its actual
target, optionally writing the identity when Core has a recent verification.
A return to the existing surface can reuse the resident view without a new
navigation. An app deep link or a reselect of LMS home navigates. On an allowed
interactive sign-in landing, Core can validate its saved identity through the
school, sign in once if needed, write the identity to the native store and
reopen the original target. A configured manual/unsigned entry, the user's
sign-out and cancellation take their own paths. The browser and Core HTTP
client hold distinct site sessions.

The desktop forwards the finished navigation to Core. While the operation owns
the cover, Core publishes `SigningIn` and the desktop hides the resident view.
A later page event can therefore determine when the user sees LMS long after
the password/TOTP exchange succeeded. The 1.4.1 and investigated main revisions
have the same school-browser and school-session implementation. [Recovery
operation](../../crates/app-core/src/school_browser/engine/operation.rs) · [Core
page state](../../crates/app-core/src/school_browser/engine/mod.rs) · [Native
visibility](../../apps/desktop/src-tauri/src/school_browser_native.rs)

The transport already pools connections. Identity-provider request starts are
spaced at least 300 ms apart per host. The operation deadline caps a slow
attempt. In these Mac traces the long post-login interval followed the native
dispatch, outside Core's HTTP exchange. An engineering issue worth keeping
separate is the classification of HTTP 408/429. The transport counts them as
transient, while a response reaching the login walk as HTTP below 500 can
become an unknown page and, after sending credentials, a recorded refusal.
Neither status occurred in the two LMS opens. [Transport classifications](../../crates/app-core/src/net/mod.rs)
· [Login outcomes](../../crates/app-core/src/school_session/login.rs)

## Diagnosing the next slow open

In a desktop development build made with `--features dev-web-diagnostics`,
the two MCP tools expose the desktop's normal Web tab and the measurements
below. The December 1 run verified both tools and their timing samples against
the real LMS. The restart run also captured a covered recovery. An instrumented visit with
the long final navigation seen on November 30 is still missing.

1. On the user's usual Mac and network, open LMS from the Web tab as usual,
   or call `school_web_open` with `{"target":{"kind":"lms"}}`. Read
   `school_web_status` with the returned `operationId`. For a manual visit,
   call it without arguments while LMS is still in front and keep the ID.
2. Read again after the page finishes. Repeat once in the same process. Note
   whether the app had been idle, the original entry (site, course or
   assignment), and whether a VPN/network transition actually occurred.
   `application_logs` supplies the timestamped Core identity checks, credential
   attempts, cover events and the same native observations. A user sharing a
   manually observed incident only needs to identify the entry and approximate
   local time when the agent can read the running app.
3. Compare the two operations. The operation milestones use monotonic
   milliseconds from the same app-session origin as the view events. Each
   view has a generation. The foreground status includes the requested cover,
   a history of cover transitions, the host's last successful show/hide and
   the category of the current page.
   Native events describe that view. Wry does not supply an action ID in the
   callback. Overlapping navigations can therefore make association ambiguous.
   A finished sample and its own optional timing share a document sample ID.
4. On an official LMS reading page, the desktop captures numerical Navigation
   Timing and Resource Timing from the existing document. The sample includes
   request start, first and last response byte, DNS and connection durations,
   TLS when available, DOM content loaded, load end, optional first contentful
   paint, and the longest
   recorded resource's initiator class, origin relation, duration and end time.
   The document's own clock at sampling and its hidden flag are included. The
   script executed between its native finish and timing records. To place a
   paint on Core's clock, subtract `sampledMs - firstContentfulPaintMs` from
   each native timestamp. The result is an interval with that uncertainty.
   The page returns aggregates only. No additional school request is sent.
   The script is skipped on login and submission-action pages.

| Observed pattern | What it distinguishes |
|---|---|
| Long dispatch → first native document, especially with repeated hand-off or sign-in documents | Investigate redirects, identity recovery and time before document content starts. Cross-origin redirects may be opaque to the page's timing API. |
| Long request start → first response byte on the final document | The delay is before the HTML response starts. It includes network transit and school/server processing. An origin-side request trace or a school-provided Server-Timing metric is needed to separate them. |
| Large DNS/connect interval, or a long response body transfer | Investigate connection establishment or HTML transfer on that device/network. Reused connections and cached responses can show zero-duration phases. |
| HTML arrives quickly, then DOM/paint/load trails it | Inspect resource count, longest observed resource and its end relative to the load event. An expensive resource is a lead, not proof it blocked rendering. Main-thread script work may also delay parsing or paint. |
| HTML and paint complete well before the host reports the page shown | Inspect the interval from Core's identity write through the finish callback and the native show call. A native show is presentation state. Paint timing is a browser-reported milestone and can be unavailable on a hidden document. |
| Resource/paint details are missing | Check whether the final document qualified for sampling and remained current. Use native milestones for the available interval. Cross-origin privacy, the resource buffer, and browser support affect which details can be observed. |

The comparison above localizes a single occurrence. A distribution over
ordinary opens, separated by whether the school identity actually expired,
is needed to estimate typical time or a p95. [Navigation Timing](https://www.w3.org/TR/navigation-timing-2/)
· [Resource Timing](https://www.w3.org/TR/resource-timing/) · [Paint Timing](https://www.w3.org/TR/paint-timing/)
· [Server Timing](https://www.w3.org/TR/server-timing/)

## Cost of the MCP implementation on ordinary desktop visits

The initial implementation at `31088310` collected the following data on all
desktop visits, even with agent access turned off. The development feature
`dev-web-diagnostics` now isolates these costs. Select it with
`yarn desktop:dev --features dev-web-diagnostics`. The renderer, native host
and Core all participate in the diagnostic build. A default desktop build
uses the ordinary presenter and load callback. Release builds reject the
diagnostic feature. The 1.4.1 measurements above predate both changes.

| Path | Work in a diagnostic build |
|---|---|
| Desktop workspace becomes ready | The renderer registers a foreground-open listener and reads the pending slot once. Subsequent deliveries are event-driven. An ordinary click bypasses the agent's presentation mutex and access-setting lookup. |
| School WebView navigates or changes visibility | Each HTTP(S) main-document start and finish is classified. Native visibility and Core cover changes also reach the recorder. The finish observation runs synchronously before the original loaded handler. |
| Core opens or recovers a school page | Operation milestones and view events are retained for up to 32 operations and 128 view events. The recorder writes INFO entries while holding the browser state mutex. The logger formats and redacts the message, locks its own buffer and writes to stderr. Lock contention and log cost on the presentation path have not been timed. |
| An eligible LMS document finishes | After invoking the existing loaded handler, the host schedules one JavaScript evaluation. It reads the document's performance entries, visits each buffered resource and returns a numerical summary. Collection adds a WebView round trip and work proportional to the buffered resource count. The school navigation and credentials flow issue their usual requests. |

The `application_logs` tool paginates the existing diagnostic buffer when
called. The WebView additions carry a foreground operation ID through React,
the native bridge and the browser engine, and put diagnostic history beside
the engine's navigation state. This adds a maintenance dependency between
diagnostics and changes to the login flow. [Desktop callback](../../apps/desktop/src-tauri/src/school_web.rs)
· [Core recorder](../../crates/app-core/src/school_browser/engine/inspection.rs)
· [Application logger](../../crates/app-core/src/diagnostics.rs)

Ordinary visits retain the product's Settings log. Detailed retrospective
timings require reproducing the visit in the instrumented development app.
A wall-clock comparison between build variants remains unmeasured.

### Related source audit

- macOS drag hit testing and desktop view enumeration formatted traces on the
  normal input and visibility paths. The web diagnostics feature now owns
  these traces. The native drag acceptance and focus rules serve every build.
- The desktop interaction recorder previously wrapped Tauri calls under every
  Vite dev server and initialized its clock through ordinary frontend imports.
  Its server middleware, IPC wrapper and frontend recorder now share the
  existing opt-in, `VITE_INTERACTION_TRACE=1` with the dev server.
- Matrix camera capture also retains per-frame timings and writes
  `matrix-scan/latest.json` at session end. The camera acceptance procedure
  consumes that report. This separate production cost remains. The native
  frame capture timestamps also drive tracking. [Camera capture](../../apps/desktop/src/platform/matrix-camera.ts)
- The iOS and Android shells use the mobile Core feature set. Their school
  browsing path does not register these MCP tools. Desktop submission recovery
  and the Settings diagnostics export have product consumers independent of
  a connected agent.

## Architectural recommendation

Keep the direct native navigation for a healthy site and the existing Core
credential flow for an expired identity. The smallest presentation change
would switch the message to “Opening LMS” after identity delivery. To give the
user the page earlier, recognize a current official sign-in main document
when it commits and release the cover when a presentable target document for
the corresponding navigation commits and its identity write has ended. Keep
full load completion as its own fact. A URL or a commit alone does not
authenticate the global account. Preserve the existing cancellation, manual
sign-in and sign-out semantics, and keep credential submissions and other
non-idempotent requests out of automatic replay. [WebKit navigation](https://developer.apple.com/documentation/webkit/wknavigationdelegate/webview%28_%3Adidcommit%3A%29)
· [WebView2 events](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/navigation-events)
· [HTTP retry semantics](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2)

Trying a previously issued local identity once on the confirmed sign-in page
could save the independent 1.193 s verification in the iPhone case. The Mac's
old identity had expired, so an optimistic retry there could add another native
round trip. That policy would change the existing identity-write agreement.
Measure the division above before considering it. The MCP instrumentation and
foreground opener leave the current recovery and cover policy in force.
[Prior real-school session experiments](school-http-sign-in.md#5-session-experiment-one-identity-many-site-sessions)
