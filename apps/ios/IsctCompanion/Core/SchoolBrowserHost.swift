import Foundation
import IsctCore
import Network
import OSLog
import UIKit
import WebKit

/// Native storage and UI transport for Core's resident views and popup trees.
/// Port methods arrive on Core workers and only enqueue main-thread work.
///
/// - Navigation: `decidePolicyFor` reports URL, frame and navigation
///   type (`.formResubmitted` with whether it travels through history) and
///   applies Allow / External / Deny / SkipEntry.
/// - Popups: `createWebViewWith` returns a web view built from WebKit's own
///   configuration, so a posted form and `window.opener` survive. It covers
///   its site's view inside the web screen until the page closes it
///   (`webViewDidClose`) or the person does, as a sibling of the view in
///   whatever holds it, never a subview of a web view: WebKit answers a drag
///   (iPad drag and drop) at the outermost web view under it. The host moves
///   and sizes the popups with their view (`arrangePopups`).
/// - History: whether each view's and popup's own history can go back or
///   forward goes to Core when a page commits or finishes, when the list
///   changes in place, and when a popup is created. Core decides what Back
///   and Forward do, closing a popup at the start of its history included.
/// - Page dialogs and `window.print()` appear only for a page on screen; a
///   hidden view gets Cancel and prints nothing.
/// - Looks: the sites' looks Core sends (`setLook`) are user scripts at
///   document start in each view's content controller, which WebKit gives
///   the view's popups too, so they run before the page's own scripts and
///   its first paint.
/// - Load failures, cancellations included, go to Core, which decides what
///   the web screen shows (`school-web-page`).
final class SchoolBrowserHost: NSObject, NativeBrowser, @unchecked Sendable {
    fileprivate static let log = Logger(subsystem: "app.isctcompanion", category: "school-web")
    private let lock = NSLock()
    private var events: BrowserEvents?
    private var closedForGood = false
    /// Whether the device has a usable network, read when a load reports
    /// "offline" (see `failure`).
    private let network: NWPathMonitor = {
        let monitor = NWPathMonitor()
        monitor.start(queue: .global(qos: .utility))
        return monitor
    }()

    // Main-thread state.
    @MainActor private var views: [SchoolSite: SchoolPage] = [:]
    /// Open popups in opening order, so every popup follows its opener.
    @MainActor private var popups: [SchoolPage] = []
    /// Views with a store of their own for signing in by hand
    /// (`ensureApart`), and the sites whose views each stands in for.
    @MainActor private var apart: [(page: SchoolPage, over: [SchoolSite])] = []
    /// Disposed views and popups whose files are still being written; each
    /// leaves once its last transfer ends.
    @MainActor private var finishing: Set<SchoolPage> = []
    /// The surface Core put in front (`present`): the screen that holds its
    /// site's view, and the only site whose pages save files.
    @MainActor private(set) var presented: SchoolWebSurface?
    /// The sites' looks Core sent (`setLook`), for every view and popup from
    /// the start of each document.
    @MainActor private var look: [String] = []
    /// Core presented a surface or a view was created, so screens re-check
    /// what they hold.
    @MainActor var onPresentationChanged: (() -> Void)?
    @MainActor var onOpenExternal: ((URL) -> Void)?
    @MainActor var onDownload: ((URL) -> Void)?
    @MainActor var onDownloadError: ((Error) -> Void)?
    @MainActor var onNativeDialog: ((UUID, Bool) -> Void)?

    // MARK: NativeBrowser (Core worker threads)

    func attach(events: BrowserEvents) throws {
        lock.withLock { self.events = events }
    }

    func ensure(browser: BrowserId, initialUrl: String) throws {
        try admit()
        DispatchQueue.main.async { self.create(browser, initialUrl) }
    }

    func ensureApart(browser: BrowserId, initialUrl: String, over: [SchoolSite]) throws {
        try admit()
        DispatchQueue.main.async { self.createApart(browser, initialUrl, over: over) }
    }

    func apartCookies(browser: BrowserId) async throws -> [WebCookieRead] {
        try await Task { @MainActor in
            guard let page = self.apart.first(where: { $0.page.id == browser })?.page else { throw SdkError.Closed }
            return await WebCookieSeed.schoolCookies(of: page.webView.configuration.websiteDataStore)
        }.value
    }

    func dispatch(command: BrowserCommand) throws {
        try admit()
        DispatchQueue.main.async { self.perform(command) }
    }

    func dispose(browser: BrowserId) throws {
        DispatchQueue.main.async {
            self.discard(browser)
            try? self.listener()?.closed(browser: browser)
        }
    }

    func present(front: SchoolWebSurface?) throws {
        DispatchQueue.main.async { self.presented = front; self.onPresentationChanged?() }
    }

    func setLook(scripts: [String]) throws {
        try admit()
        DispatchQueue.main.async {
            self.look = scripts
            for page in Array(self.views.values) + self.apart.map(\.page) {
                self.addScripts(to: page.webView.configuration.userContentController)
            }
        }
    }

    /// While Core signs a view in, it and its popups are out of sight and
    /// take no touch; the web screen shows Core's panel (`access`) instead.
    func cover(browser: BrowserId, covered: Bool) throws {
        DispatchQueue.main.async {
            let covering: [SchoolPage] =
                if let view = self.views[browser.site], view.id == browser {
                    [view] + self.popups.filter { $0.id.site == browser.site }
                } else {
                    self.apart.map(\.page).filter { $0.id == browser }
                }
            for page in covering {
                page.webView.isHidden = covered
                page.webView.isUserInteractionEnabled = !covered
            }
        }
    }

    func shutdown() throws {
        lock.withLock {
            closedForGood = true
        }
        DispatchQueue.main.async {
            for page in self.popups.reversed() + Array(self.views.values) + self.apart.map(\.page) + Array(self.finishing) {
                page.cancelDownloads()
                page.tearDown()
            }
            self.popups.removeAll()
            self.views.removeAll()
            self.apart.removeAll()
            self.finishing.removeAll()
        }
    }

    private func admit() throws {
        if lock.withLock({ closedForGood }) { throw SdkError.Closed }
    }

    private func listener() -> BrowserEvents? {
        lock.withLock { events }
    }

    // MARK: Presentation (main thread)

    /// What a screen holds for `site`: its resident view, if Core created
    /// one, or the sign-in by hand in its place. The view's popups are
    /// siblings the host keeps over it wherever it is held (`arrangePopups`).
    @MainActor func webView(for site: SchoolSite) -> WKWebView? {
        (signIn(over: site) ?? views[site])?.webView
    }

    @MainActor private func signIn(over site: SchoolSite) -> SchoolPage? {
        apart.first { $0.over.contains(site) }?.page
    }

    /// Puts `site`'s popups over its view again: in the view's superview,
    /// above the view in opening order, with its frame and resizing. A
    /// container that takes the view calls this right after.
    @MainActor func arrangePopups(_ site: SchoolSite) {
        guard let view = views[site]?.webView, let container = view.superview else { return }
        var below: UIView = view
        for popup in popups where popup.id.site == site {
            popup.webView.frame = view.frame
            popup.webView.autoresizingMask = view.autoresizingMask
            container.insertSubview(popup.webView, aboveSubview: below)
            below = popup.webView
        }
    }

    /// The page the person sees for `site`: its newest popup, else its view.
    @MainActor private func frontWebView(for site: SchoolSite) -> WKWebView? {
        (signIn(over: site) ?? popups.last { $0.id.site == site } ?? views[site])?.webView
    }

    /// Closes the newest popup over `site`'s view, and any it opened, or the
    /// sign-in by hand in its place, as the web screen's close bar asks.
    @MainActor func closeFrontPopup(_ site: SchoolSite) {
        if let signIn = signIn(over: site) {
            discard(signIn.id)
            try? listener()?.closed(browser: signIn.id)
            return
        }
        guard let front = popups.last(where: { $0.id.site == site }) else { return }
        closePopup(front.id)
    }

    /// Loads `url` in the page the person sees for `site` (a notice's Retry).
    /// The navigation goes through Core's decision like any other.
    @MainActor func retry(_ site: SchoolSite, url: URL) {
        frontWebView(for: site)?.load(URLRequest(url: url))
    }

    /// Takes a site's view, with its popups, out of the screen that held it,
    /// so its page goes hidden. A popup alone only moves with its view.
    @MainActor func detach(_ webView: WKWebView) {
        if apart.contains(where: { $0.page.webView === webView }) { return webView.removeFromSuperview() }
        guard let site = views.first(where: { $0.value.webView === webView })?.key else { return }
        webView.removeFromSuperview()
        for popup in popups where popup.id.site == site { popup.webView.removeFromSuperview() }
    }

    /// The controller to present a page's dialog or print panel from, when
    /// the page is on screen: its site presented by Core, in a window, the
    /// app in front.
    @MainActor fileprivate func presenter(for page: SchoolPage) -> UIViewController? {
        guard (try? listener()?.canPresentUi(browser: page.id)) == true, !page.webView.isHidden, UIApplication.shared.applicationState == .active,
            let window = page.webView.window, var top = window.rootViewController
        else { return nil }
        while let next = top.presentedViewController, !next.isBeingDismissed { top = next }
        return top.isBeingDismissed ? nil : top
    }

    /// The text scales offered for school pages, in percent.
    static let textScales = [100, 115, 130]
    /// Where the chosen scale is kept on this device (設定 › ウェブ).
    static let textScaleKey = "web.textScale"

    /// Text scale for school pages, in percent; starts above 100 for readability.
    @MainActor private(set) var textScale: Int = {
        let stored = UserDefaults.standard.integer(forKey: textScaleKey)
        return textScales.contains(stored) ? stored : 115
    }()

    private static func textScaleScript(_ percent: Int) -> String {
        "document.documentElement.style.webkitTextSizeAdjust = '\(percent)%';"
    }

    /// Applies and keeps a text scale on every resident page and popup.
    @MainActor func setTextScale(_ percent: Int) {
        textScale = percent
        UserDefaults.standard.set(percent, forKey: Self.textScaleKey)
        for page in Array(views.values) + popups + apart.map(\.page) {
            page.webView.evaluateJavaScript(Self.textScaleScript(textScale))
        }
    }

    /// The scripts of a view and its popups, in place of those it had.
    @MainActor private func addScripts(to controller: WKUserContentController) {
        controller.removeAllUserScripts()
        // Larger text without zooming the layout, so fixed-width pages still fit.
        controller.addUserScript(
            WKUserScript(source: Self.textScaleScript(textScale), injectionTime: .atDocumentEnd, forMainFrameOnly: false))
        for source in look {
            controller.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
    }

    @MainActor private func create(_ id: BrowserId, _ initialUrl: String) {
        if views[id.site]?.id == id { return }
        if let previous = views[id.site] { discard(previous.id) }
        // One persistent store: every page, and the sign-in Core writes
        // into it before opening one (`WebCookieSeed`).
        let page = newPage(id, store: .default())
        views[id.site] = page
        open(page, initialUrl)
    }

    /// The store is this view's alone, in memory, and goes with it.
    @MainActor private func createApart(_ id: BrowserId, _ initialUrl: String, over: [SchoolSite]) {
        let page = newPage(id, store: .nonPersistent())
        apart.append((page, over))
        open(page, initialUrl)
    }

    @MainActor private func newPage(_ id: BrowserId, store: WKWebsiteDataStore) -> SchoolPage {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = store
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
        addScripts(to: configuration.userContentController)
        return SchoolPage(id: id, parent: nil, webView: WKWebView(frame: .zero, configuration: configuration), host: self)
    }

    @MainActor private func open(_ page: SchoolPage, _ initialUrl: String) {
        onPresentationChanged?()
        guard let url = URL(string: initialUrl) else {
            discard(page.id)
            try? listener()?.closed(browser: page.id)
            return
        }
        page.webView.load(URLRequest(url: url))
    }

    /// The open view or popup `id` names.
    @MainActor private func page(_ id: BrowserId) -> SchoolPage? {
        if let view = views[id.site], view.id == id { return view }
        return (popups + apart.map(\.page)).first { $0.id == id }
    }

    @MainActor private func perform(_ command: BrowserCommand) {
        guard let page = page(command.browser) else {
            // A command for a page that no longer exists closes that generation.
            try? listener()?.closed(browser: command.browser)
            return
        }
        let webView = page.webView
        switch command.action {
        case let .navigate(raw):
            guard let url = URL(string: raw) else {
                fail(page, cause: command.actionId, detail: "Invalid URL")
                return
            }
            webView.load(URLRequest(url: url))
        case .goBack:
            webView.goBack()
        case .goForward:
            webView.goForward()
        case let .evaluateOtp(expected, script):
            guard let listener = listener() else { return }
            // Check the native surface at execution time, after queued navigation or presentation.
            guard page.parent == nil, page.page == expected, !webView.isLoading,
                webView.isUserInteractionEnabled, presenter(for: page) != nil,
                let url = webView.url?.absoluteString,
                (try? listener.otpScriptAllowed(page: expected, actionId: command.actionId, url: url)) == true
            else {
                try? listener.otpScriptResult(page: expected, actionId: command.actionId, result: nil)
                return
            }
            webView.evaluateJavaScript(script) { result, error in
                try? listener.otpScriptResult(
                    page: expected, actionId: command.actionId, result: error == nil ? result as? String : nil)
            }
        case let .evaluate(script):
            webView.evaluateJavaScript(script) { [weak self] _, error in
                // Only a script that could not run fails the page.
                guard let self, let error = error as? WKError, error.code != .javaScriptResultTypeIsUnsupported
                else { return }
                self.fail(page, cause: command.actionId, detail: error.localizedDescription)
            }
        }
    }

    @MainActor private func fail(_ page: SchoolPage, cause: UInt64?, detail: String) {
        try? listener()?.loadFailed(page: page.nextPage(), cause: cause, url: nil, reason: .other, detail: detail)
    }

    /// Takes a view, with its popups, or a popup, with the ones it opened,
    /// off the screen and out of the host.
    @MainActor private func discard(_ id: BrowserId) {
        if let view = views[id.site], view.id == id {
            for popup in popups.reversed() where popup.id.site == id.site { forget(popup) }
            popups.removeAll { $0.id.site == id.site }
            forget(view)
            views.removeValue(forKey: id.site)
        } else if let index = apart.firstIndex(where: { $0.page.id == id }) {
            forget(apart.remove(at: index).page)
            // The views it stood in for come back.
            onPresentationChanged?()
        } else {
            var closing: Set<BrowserId> = [id]
            for popup in popups where popup.parent.map(closing.contains) == true { closing.insert(popup.id) }
            for popup in popups.reversed() where closing.contains(popup.id) { forget(popup) }
            popups.removeAll { closing.contains($0.id) }
        }
    }

    @MainActor private func forget(_ page: SchoolPage) {
        page.tearDown()
        if page.downloading { finishing.insert(page) }
    }

    /// A popup its page (`window.close()`) or the person closed. Core then
    /// forgets the popups it opened and asks for them to be disposed.
    @MainActor private func closePopup(_ id: BrowserId) {
        guard popups.contains(where: { $0.id == id }) else { return }
        discard(id)
        try? listener()?.closed(browser: id)
    }

    // MARK: Callbacks from a page

    @MainActor fileprivate func loaded(_ page: SchoolPage, url: URL?) {
        guard let url else { return }
        // WebKit exposes no request id here; never label a late load with an action.
        try? listener()?.pageLoaded(page: page.nextPage(), cause: nil, url: url.absoluteString)
    }

    @MainActor fileprivate func failed(_ page: SchoolPage, error: Error) {
        let error = error as NSError
        let url = (error.userInfo[NSURLErrorFailingURLStringErrorKey] as? String)
            ?? (error.userInfo[NSURLErrorFailingURLErrorKey] as? URL)?.absoluteString
        // WebKit shows nothing for a failed load and stays on the old page;
        // Core decides whether the web screen says so.
        try? listener()?.loadFailed(
            page: page.nextPage(), cause: nil, url: url,
            reason: Self.failure(error, online: network.currentPath.status == .satisfied),
            detail: "\(error.domain) \(error.code): \(error.localizedDescription)")
    }

    /// A coarse reason for a failed load. Cancellations are a newer load, a
    /// policy decision, or a response that became a download. WebKit also
    /// says "not connected" when the network works but has no route to the
    /// address, as for a campus-only host with a private IPv4 address on
    /// IPv6-only Wi-Fi (CLAT does not translate it), so that is unreachable.
    private static func failure(_ error: NSError, online: Bool) -> LoadFailure {
        switch (error.domain, error.code) {
        case (NSURLErrorDomain, NSURLErrorCancelled): .cancelled
        // Frame load interrupted by policy change; plug-in handled load.
        case (WKError.errorDomain, 102), (WKError.errorDomain, 204): .cancelled
        case (NSURLErrorDomain, NSURLErrorNotConnectedToInternet) where online: .unreachable
        case (NSURLErrorDomain, NSURLErrorNotConnectedToInternet), (NSURLErrorDomain, NSURLErrorDataNotAllowed),
            (NSURLErrorDomain, NSURLErrorInternationalRoamingOff):
            .offline
        case (NSURLErrorDomain, NSURLErrorCannotFindHost), (NSURLErrorDomain, NSURLErrorDNSLookupFailed): .hostNotFound
        case (NSURLErrorDomain, NSURLErrorTimedOut), (NSURLErrorDomain, NSURLErrorCannotConnectToHost),
            (NSURLErrorDomain, NSURLErrorNetworkConnectionLost):
            .unreachable
        // App Transport Security refused plain HTTP.
        case (NSURLErrorDomain, NSURLErrorAppTransportSecurityRequiresSecureConnection): .cleartext
        case (NSURLErrorDomain, NSURLErrorClientCertificateRequired...NSURLErrorSecureConnectionFailed): .insecure
        default: .other
        }
    }

    /// A navigation of `page` became a download, saved to a file or `shown`
    /// back in its view. Core disposes a popup that had nothing else to show;
    /// its transfer goes on.
    @MainActor fileprivate func becameDownload(_ page: SchoolPage, hadPage: Bool, shown: Bool) {
        try? listener()?.becameDownload(page: page.page, hadPage: hadPage, disposition: shown ? .shown : .saved)
    }

    /// A transfer of `page` ended; a disposed page goes once it has none left.
    @MainActor fileprivate func transferEnded(_ page: SchoolPage) {
        if !page.downloading { finishing.remove(page) }
    }

    /// Where `page`'s own history can go from the page it shows, for Core's
    /// Back and Forward.
    @MainActor fileprivate func historyChanged(_ page: SchoolPage) {
        try? listener()?.historyChanged(
            browser: page.id, canGoBack: page.webView.canGoBack, canGoForward: page.webView.canGoForward)
    }

    /// The facts of a navigation action. A new window's action has no target
    /// frame yet; it loads in a main frame.
    @MainActor private func facts(_ page: SchoolPage, _ action: WKNavigationAction) -> NavigationRequest? {
        guard let url = action.request.url?.absoluteString else { return nil }
        let mainFrame = action.targetFrame?.isMainFrame ?? true
        let kind: NavigationKind
        switch action.navigationType {
        case .linkActivated: kind = .link
        case .formSubmitted: kind = .formSubmit
        case .backForward: kind = .backForward
        case .reload: kind = .reload
        case .formResubmitted:
            // WebKit uses this for a reload and for history alike. It has
            // already moved its list to the entry it is going to when it
            // asks, so an entry other than the committed page's is history.
            let fromHistory = mainFrame && page.webView.backForwardList.currentItem !== page.committed
            Self.log.info(
                "Form resubmission in \(String(describing: page.id.site), privacy: .public), from history: \(fromHistory, privacy: .public)"
            )
            kind = .formResubmit(fromHistory: fromHistory)
        case .other: kind = .other
        @unknown default: kind = .unknown
        }
        // WebKit says whether the person acted only through private API,
        // which an App Store build does not call; Core counts links and forms
        // as the person's.
        // A link ⌘-clicked (iPadOS with a keyboard), which a browser opens
        // in a new tab. WebKit reports the keys from iOS 18.4.
        let commandKey: Bool
        if #available(iOS 18.4, *) { commandKey = action.modifierFlags.contains(.command) } else { commandKey = false }
        let elsewhere = action.navigationType == .linkActivated && commandKey
        return NavigationRequest(
            page: page.page, url: url, mainFrame: mainFrame, kind: kind, userGesture: false, elsewhere: elsewhere)
    }

    @MainActor fileprivate func decide(_ page: SchoolPage, _ action: WKNavigationAction) -> WKNavigationActionPolicy {
        guard let request = facts(page, action), let listener = listener(),
            let decision = try? listener.navigation(request: request)
        else { return .cancel }
        switch decision {
        case .allow:
            return action.shouldPerformDownload ? .download : .allow
        case let .external(target):
            if let target = URL(string: target) { onOpenExternal?(target) }
            return .cancel
        case .deny:
            return .cancel
        case .skipEntry:
            // The entry WebKit was going to; once the cancel has put the list
            // back, step past it.
            if let target = page.webView.backForwardList.currentItem {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak page] in page?.skip(past: target) }
            }
            return .cancel
        }
    }

    /// The popup WebKit asks for, if Core gives it one, built from WebKit's
    /// configuration and laid over its opener.
    @MainActor fileprivate func window(
        _ opener: SchoolPage, configuration: WKWebViewConfiguration, action: WKNavigationAction,
        features: WKWindowFeatures
    ) -> WKWebView? {
        guard let facts = facts(opener, action), let listener = listener() else { return nil }
        let request = NewWindowRequest(
            opener: opener.page, url: facts.url, kind: facts.kind,
            userGesture: facts.userGesture, name: nil, width: features.width?.doubleValue,
            height: features.height?.doubleValue)
        guard let decision = try? listener.newWindow(request: request) else { return nil }
        switch decision {
        case let .popup(browser):
            let popup = SchoolPage(
                id: browser, parent: opener.id,
                webView: WKWebView(frame: opener.webView.frame, configuration: configuration), host: self)
            popups.append(popup)
            // Over the view and the site's earlier popups, as their sibling.
            arrangePopups(browser.site)
            // No history yet: Core's Back closes it until it has some.
            historyChanged(popup)
            return popup.webView
        case let .external(target):
            if let target = URL(string: target) { onOpenExternal?(target) }
            return nil
        case .deny:
            return nil
        }
    }

    @MainActor fileprivate func closedByPage(_ page: SchoolPage) {
        // A view is not one a script opened, so only popups close this way.
        if page.parent != nil { closePopup(page.id) }
    }

    /// `window.print()`: the system print panel for a page on screen.
    @MainActor fileprivate func printPage(_ page: SchoolPage) {
        guard let presenter = presenter(for: page) else { return }
        let controller = UIPrintInteractionController.shared
        let info = UIPrintInfo.printInfo()
        info.outputType = .general
        info.jobName = page.webView.title ?? ""
        controller.printInfo = info
        controller.printFormatter = page.webView.viewPrintFormatter()
        if presenter.traitCollection.userInterfaceIdiom == .pad {
            let view = page.webView
            controller.present(from: CGRect(x: view.bounds.midX, y: view.bounds.minY, width: 1, height: 1), in: view, animated: true)
        } else {
            controller.present(animated: true)
        }
    }
}

/// A page dialog's answer, given to WebKit exactly once: a string is OK (the
/// entered text for `prompt()`), nil is Cancel. WebKit raises if a handler
/// is dropped unanswered, so a dialog that ends without an answer (never
/// shown, or torn down with its page) answers Cancel when it goes.
private final class Reply {
    private var send: ((String?) -> Void)?

    init(_ send: @escaping (String?) -> Void) { self.send = send }

    func answer(_ value: String?) {
        send?(value)
        send = nil
    }

    deinit {
        guard let send else { return }
        DispatchQueue.main.async { send(nil) }
    }
}

/// One school view or popup: its WKWebView, load sequence and delegates.
@MainActor
private final class SchoolPage: NSObject, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    let id: BrowserId
    /// The view or popup that opened this popup; nil for a site's view.
    let parent: BrowserId?
    let webView: WKWebView
    private(set) var sequence: UInt64 = 0
    /// The history entry of the last committed page. A form resubmission
    /// whose entry differs travels through history instead of reloading.
    private(set) var committed: WKBackForwardListItem?
    private var committedLoad: (navigation: WKNavigation, url: URL?)?
    private weak var host: SchoolBrowserHost?
    /// A same-document navigation (`pushState`) changes the history with no
    /// commit or finish.
    private var historyObservations: [NSKeyValueObservation] = []
    /// WebKit holds its delegate weakly. The page owns each native transfer
    /// until completion or disposal, including its temporary file.
    /// Transfers of this page; `shown` is the response of an attachment
    /// loaded back into the view once it is fetched.
    private var downloads: [ObjectIdentifier: (download: WKDownload, file: URL?, shown: URLResponse?)] = [:]

    init(id: BrowserId, parent: BrowserId?, webView: WKWebView, host: SchoolBrowserHost) {
        self.id = id
        self.parent = parent
        self.webView = webView
        self.host = host
        super.init()
        webView.allowsBackForwardNavigationGestures = true
        webView.navigationDelegate = self
        webView.uiDelegate = self
        historyObservations = [\WKWebView.canGoBack, \WKWebView.canGoForward].map { path in
            webView.observe(path, options: [.new]) { [weak self] _, _ in
                Task { @MainActor in
                    guard let self else { return }
                    self.host?.historyChanged(self)
                }
            }
        }
    }

    var page: PageId { PageId(browser: id, sequence: sequence) }

    func nextPage() -> PageId {
        sequence += 1
        return page
    }

    var downloading: Bool { !downloads.isEmpty }

    /// Stops the page and takes it off the screen. Its transfers go on until
    /// their files are written.
    func tearDown() {
        webView.stopLoading()
        webView.removeFromSuperview()
    }

    /// Moves one entry beyond `target` in the direction it lies from the
    /// current entry, so the form it would resend is never sent.
    func skip(past target: WKBackForwardListItem) {
        let list = webView.backForwardList
        let offset: Int? =
            if let index = list.backList.firstIndex(where: { $0 === target }) {
                index - list.backList.count - 1
            } else if let index = list.forwardList.firstIndex(where: { $0 === target }) {
                index + 2
            } else {
                nil
            }
        guard let offset else {
            SchoolBrowserHost.log.info("Skipped resubmission: the history had not moved; staying on the page")
            return
        }
        if let item = list.item(at: offset) { webView.go(to: item) }
    }

    // MARK: Navigation

    func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
    ) {
        guard let host else { return decisionHandler(.cancel) }
        decisionHandler(host.decide(self, action))
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
        decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
    ) {
        // Displayable Moodle attachments otherwise commit an empty page.
        decisionHandler(Self.attachment(response) || !response.canShowMIMEType ? .download : .allow)
    }

    private static func attachment(_ response: WKNavigationResponse) -> Bool {
        (response.response as? HTTPURLResponse)?
            .value(forHTTPHeaderField: "Content-Disposition")?
            .split(separator: ";").first?.trimmingCharacters(in: .whitespaces).lowercased() == "attachment"
    }

    /// A main-frame attachment WebKit can show that Core lets show in place
    /// (a PDF, an image, media): fetched, then loaded back into the view, so
    /// WebKit's own viewer opens it, a PDF's password field included, as on
    /// macOS. Everything else is a file.
    private static func shownInPlace(_ response: WKNavigationResponse) -> Bool {
        response.isForMainFrame && attachment(response) && response.canShowMIMEType
            && attachmentShownInPlace(mime: response.response.mimeType ?? "")
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        committed = webView.backForwardList.currentItem
        if let navigation { committedLoad = (navigation, webView.url) }
        host?.historyChanged(self)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        host?.historyChanged(self)
        // An old finish must not borrow the URL of a newer navigation.
        guard let committedLoad, committedLoad.navigation === navigation else { return }
        host?.loaded(self, url: committedLoad.url)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        host?.failed(self, error: error)
    }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error
    ) {
        host?.failed(self, error: error)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        webView.reload()
    }

    // MARK: Windows, dialogs, printing

    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for action: WKNavigationAction, windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        host?.window(self, configuration: configuration, action: action, features: windowFeatures)
    }

    func webViewDidClose(_ webView: WKWebView) {
        host?.closedByPage(self)
    }

    func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void
    ) {
        present(message, frame: frame, cancel: false, field: nil, reply: Reply { _ in completionHandler() })
    }

    func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void
    ) {
        present(message, frame: frame, cancel: true, field: nil, reply: Reply { completionHandler($0 != nil) })
    }

    func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (String?) -> Void
    ) {
        present(prompt, frame: frame, cancel: true, field: defaultText ?? "", reply: Reply { completionHandler($0) })
    }

    /// Shows a page dialog, titled with the initiating frame's origin as in
    /// Safari so an embedded page cannot pass its text off as the school's.
    /// A page that is not on screen raises no UI: dropping `reply` answers
    /// Cancel, as WebKit does without a delegate.
    private func present(_ message: String, frame: WKFrameInfo, cancel: Bool, field: String?, reply: Reply) {
        guard let presenter = host?.presenter(for: self) else { return }
        let origin = frame.securityOrigin
        let title: String? =
            origin.host.isEmpty ? nil : origin.port == 0
            ? "\(origin.protocol)://\(origin.host)" : "\(origin.protocol)://\(origin.host):\(origin.port)"
        let alert = UIAlertController(title: title ?? message, message: title == nil ? nil : message, preferredStyle: .alert)
        if let field { alert.addTextField { $0.text = field } }
        alert.addAction(UIAlertAction(title: t("common.ok"), style: .default) { [weak alert] _ in
            reply.answer(alert?.textFields?.first?.text ?? "")
        })
        if cancel {
            alert.addAction(UIAlertAction(title: t("common.cancel"), style: .cancel) { _ in reply.answer(nil) })
        }
        trackPrompt(alert)
        presenter.present(alert, animated: true)
    }

    /// A server asking for a user name and password (HTTP Basic, Digest,
    /// NTLM) gets the sign-in alert a browser shows, on the page the person is
    /// looking at; every other challenge (server trust, client certificates)
    /// is WebKit's. The credential lasts for this session and is never stored.
    func webView(
        _ webView: WKWebView, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let space = challenge.protectionSpace
        guard
            [NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodNTLM]
                .contains(space.authenticationMethod),
            let presenter = host?.presenter(for: self)
        else {
            // Without a credential the server's own 401 page shows, as in a
            // browser after Cancel.
            return completionHandler(.performDefaultHandling, nil)
        }
        let alert = UIAlertController(
            title: t("schoolWeb.signIn.title", ["site": schoolSiteName(url: "https://\(space.host)/").map { t($0) } ?? space.host]),
            message: challenge.previousFailureCount > 0 ? t("schoolWeb.signIn.retry") : nil,
            preferredStyle: .alert)
        alert.addTextField {
            $0.placeholder = t("schoolWeb.signIn.user")
            $0.textContentType = .username
            $0.autocapitalizationType = .none
            $0.autocorrectionType = .no
        }
        alert.addTextField {
            $0.placeholder = t("schoolWeb.signIn.password")
            $0.textContentType = .password
            $0.isSecureTextEntry = true
        }
        alert.addAction(UIAlertAction(title: t("common.cancel"), style: .cancel) { _ in
            completionHandler(.performDefaultHandling, nil)
        })
        alert.addAction(UIAlertAction(title: t("schoolWeb.signIn.button"), style: .default) { [weak alert] _ in
            let fields = alert?.textFields ?? []
            completionHandler(
                .useCredential,
                URLCredential(
                    user: fields.first?.text ?? "", password: fields.last?.text ?? "", persistence: .forSession))
        })
        trackPrompt(alert)
        presenter.present(alert, animated: true)
    }

    private func trackPrompt(_ alert: UIAlertController) {
        let id = UUID()
        let tracker = SchoolPromptVisibility(frame: .zero)
        tracker.report = { [weak host = host] shown in host?.onNativeDialog?(id, shown) }
        alert.view.addSubview(tracker)
    }

    /// `window.print()` reaches WebKit's private
    /// `_webView:printFrame:pdfFirstPageSize:completionHandler:`; without it
    /// nothing happens. The page goes on at once and the panel follows, so
    /// the print formatter never waits on a page held in `print()`.
    @objc(_webView:printFrame:pdfFirstPageSize:completionHandler:)
    func printFrame(_ webView: WKWebView, frame: AnyObject?, pdfFirstPageSize: CGSize, completionHandler: @escaping () -> Void) {
        completionHandler()
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.host?.printPage(self)
        }
    }

    // MARK: Downloads

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        receive(download, shown: nil)
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        receive(download, shown: Self.shownInPlace(navigationResponse) ? navigationResponse.response : nil)
    }

    /// Reported for this page, the one whose navigation it was, never
    /// `download.webView`: for a popup with nothing committed WebKit names
    /// the opener there. Only a site the person is looking at saves or shows
    /// files; any other transfer stops here.
    private func receive(_ download: WKDownload, shown: URLResponse?) {
        guard host?.presented?.site == id.site else {
            download.delegate = nil
            download.cancel { _ in }
            return
        }
        downloads[ObjectIdentifier(download)] = (download, nil, shown)
        download.delegate = self
        host?.becameDownload(self, hadPage: committed != nil, shown: shown != nil)
    }

    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping @MainActor (URL?) -> Void
    ) {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("isct-web-\(UUID().uuidString)", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let name = (suggestedFilename as NSString).lastPathComponent
            let file = directory.appendingPathComponent(name.isEmpty || name == "." || name == ".." ? "download" : name)
            downloads[ObjectIdentifier(download)] = (download, file, downloads[ObjectIdentifier(download)]?.shown)
            completionHandler(file)
        } catch {
            try? FileManager.default.removeItem(at: directory)
            completionHandler(nil)
            host?.onDownloadError?(error)
        }
    }

    func downloadDidFinish(_ download: WKDownload) {
        let item = downloads.removeValue(forKey: ObjectIdentifier(download))
        host?.transferEnded(self)
        guard let file = item?.file else { return }
        guard let shown = item?.shown, let url = shown.url else {
            host?.onDownload?(file)
            return
        }
        // The same response minus its headers, so WebKit displays it.
        let data = try? Data(contentsOf: file)
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        guard let data else { return }
        let response = URLResponse(
            url: url, mimeType: shown.mimeType, expectedContentLength: data.count, textEncodingName: shown.textEncodingName)
        webView.loadSimulatedRequest(URLRequest(url: url), response: response, responseData: data)
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        if let file = downloads.removeValue(forKey: ObjectIdentifier(download))?.file {
            try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        }
        host?.transferEnded(self)
        host?.onDownloadError?(error)
    }

    func cancelDownloads() {
        for item in downloads.values {
            item.download.delegate = nil
            item.download.cancel { _ in
                if let file = item.file { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
            }
        }
        downloads.removeAll()
    }
}


/// Reports the native window lifetime without changing WebKit's answer callbacks.
@MainActor private final class SchoolPromptVisibility: UIView {
    var report: ((Bool) -> Void)?
    private var shown = false

    override func didMoveToWindow() {
        super.didMoveToWindow()
        let visible = window != nil
        guard visible != shown else { return }
        shown = visible
        report?(visible)
    }
}
