import IsctCore
import SwiftUI
import WebKit

/// Hosts the retained page only while this surface owns it.
private struct SiteWebView: UIViewRepresentable {
    let site: SchoolSite
    let surface: String
    let host: SchoolBrowserHost
    /// Changes when Core created a view, so the container attaches it.
    let revision: Int
    /// Pull to refresh, as in Safari; Core reloads the page.
    var refresh: (() -> Void)?

    func makeUIView(context: Context) -> Container {
        let container = Container(host: host)
        container.backgroundColor = .systemBackground
        return container
    }

    func updateUIView(_ container: Container, context: Context) {
        container.site = site
        container.surface = surface
        container.refresh = refresh
        container.claim()
    }

    static func dismantleUIView(_ container: Container, coordinator: ()) {
        container.release()
    }

    final class Container: UIView {
        let host: SchoolBrowserHost
        var site: SchoolSite?
        var surface: String?
        var refresh: (() -> Void)?
        /// One per container: the site's view carries it while held here.
        /// The spinner stays until the reloaded page has loaded.
        private lazy var refreshControl: UIRefreshControl = {
            let control = UIRefreshControl()
            control.addAction(UIAction { [weak self] _ in
                guard let self else { return }
                refresh?()
                awaitingLoad = true
                // Core may answer the pull without loading (signing the view
                // in first, or nothing to reload); a load that never starts
                // must not leave the spinner up.
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                    guard let self, awaitingLoad, held?.isLoading != true else { return }
                    finishRefresh()
                }
            }, for: .valueChanged)
            return control
        }()
        /// A pull is waiting for its load to finish.
        private var awaitingLoad = false
        /// WebKit's own progress for the held page, along the top edge.
        private let progress: UIProgressView = {
            let bar = UIProgressView(progressViewStyle: .bar)
            bar.trackTintColor = .clear
            bar.progressTintColor = UIColor(Theme.accent)
            bar.alpha = 0
            return bar
        }()
        private var observations: [NSKeyValueObservation] = []
        private var held: WKWebView? { subviews.lazy.compactMap { $0 as? WKWebView }.first }

        init(host: SchoolBrowserHost) {
            self.host = host
            super.init(frame: .zero)
            progress.frame = CGRect(x: 0, y: 0, width: bounds.width, height: progress.intrinsicContentSize.height)
            progress.autoresizingMask = [.flexibleWidth]
            addSubview(progress)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { release() } else { claim() }
        }

        /// Shows this container's site, detaching any other site it held. The
        /// host keeps a site's popups next to its view (`arrangePopups`), so
        /// detaching a view takes its popups along and detaching a popup alone
        /// does nothing.
        func claim() {
            guard window != nil, let site else { return }
            guard let front = host.presented, front.id == surface, front.site == site else {
                release()
                return
            }
            for case let held as WKWebView in subviews where held !== host.webView(for: site) {
                host.detach(held)
            }
            guard let webView = host.webView(for: site), webView.superview !== self else { return }
            webView.frame = bounds
            webView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            if refresh != nil { webView.scrollView.refreshControl = refreshControl }
            insertSubview(webView, belowSubview: progress)
            observe(webView)
            host.arrangePopups(site)
        }

        /// Follows the held view's loading: the bar shows its progress, and a
        /// pull's spinner ends when the load does.
        private func observe(_ webView: WKWebView) {
            observations = [
                webView.observe(\.estimatedProgress, options: [.initial, .new]) { [weak self] view, _ in
                    MainActor.assumeIsolated { self?.showProgress(view) }
                },
                webView.observe(\.isLoading, options: [.initial, .new]) { [weak self] view, _ in
                    MainActor.assumeIsolated {
                        self?.showProgress(view)
                        if !view.isLoading, self?.awaitingLoad == true { self?.finishRefresh() }
                    }
                },
            ]
        }

        private func showProgress(_ view: WKWebView) {
            let loading = view.isLoading && view.estimatedProgress < 1
            if loading {
                progress.setProgress(Float(view.estimatedProgress), animated: progress.alpha > 0)
                UIView.animate(withDuration: Theme.motionBase) { self.progress.alpha = 1 }
            } else if progress.alpha > 0 {
                // Full, then fades; the next load starts from empty.
                progress.setProgress(1, animated: true)
                UIView.animate(withDuration: Theme.motionBase) { self.progress.alpha = 0 } completion: { finished in
                    guard finished else { return }
                    self.progress.setProgress(0, animated: false)
                }
            }
        }

        private func finishRefresh() {
            awaitingLoad = false
            refreshControl.endRefreshing()
        }

        /// Detaches whatever view it holds; out of the window, its page is hidden.
        func release() {
            observations = []
            if awaitingLoad { finishRefresh() }
            progress.alpha = 0
            for case let held as WKWebView in subviews {
                if held.scrollView.refreshControl === refreshControl { held.scrollView.refreshControl = nil }
                host.detach(held)
            }
        }
    }
}

/// ウェブ tab: one view per site under a standard navigation bar.
/// The title is the site and its menu switches sites (long-pressing the tab
/// does too); back and forward sit leading, page actions in the trailing
/// menu, and a pull reloads. Tapping the tab again returns the site home.
struct WebTabScreen: View {
    @Environment(WebRouter.self) private var web
    /// This instance's surface: SwiftUI may build a new tab screen before the
    /// old one disappears.
    @State private var surface = "web-tab-\(UUID().uuidString)"

    var body: some View {
        ZStack {
            // The page stays between the bars. Running it under them, as
            // Safari does, left the bars clear on iOS 18: they only draw
            // their material once they see a SwiftUI scroll view scrolled,
            // and the web view's scrolling is UIKit's.
            SiteWebView(
                site: web.tabSite,
                surface: surface,
                host: web.browser,
                revision: web.attachRevision,
                refresh: { web.reload(web.tabSite) }
            )
            if web.browser.webView(for: web.tabSite) == nil && web.error == nil {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            SignInCover(site: web.tabSite)
            if let error = web.error {
                WebProblem(text: error, dismiss: web.dismissError)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { PageBars(site: web.tabSite) }
        .background(Theme.bg)
        .navigationTitle(WebRouter.name(web.tabSite))
        .navigationBarTitleDisplayMode(.inline)
        .toolbarTitleMenu {
            ForEach(WebRouter.tabSites, id: \.self) { site in
                Button {
                    web.choose(site)
                } label: {
                    if site == web.tabSite {
                        Label(WebRouter.name(site), systemImage: "checkmark")
                    } else {
                        Text(WebRouter.name(site))
                    }
                }
            }
        }
        .toolbar {
            ToolbarItemGroup(placement: .topBarLeading) {
                Button { web.back(web.tabSite) } label: { Image(systemName: "chevron.backward") }
                    .accessibilityLabel(t("common.previousPage"))
                    .disabled(web.pages[web.tabSite]?.back != true)
                Button { web.forward(web.tabSite) } label: { Image(systemName: "chevron.forward") }
                    .accessibilityLabel(t("common.nextPage"))
                    .disabled(web.pages[web.tabSite]?.forward != true)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                StylesButton(site: web.tabSite)
                PageActions(site: web.tabSite)
            }
        }
        .onAppear {
            web.tabSurface = surface
            web.showTab(web.tabSite)
        }
        .onDisappear { web.leave(surface) }
    }
}

/// The site's styles, the app's look and the person's own, on
/// or off: shown only when Core's page has a switch, that is when there are
/// some. Tinted while on; Core reloads the page when it turns.
private struct StylesButton: View {
    let site: SchoolSite
    @Environment(WebRouter.self) private var web

    var body: some View {
        if let on = web.pages[site]?.styles {
            let label = t(on ? "web.turnOffSiteStyles" : "web.turnOnSiteStyles")
            Button { web.setStyles(site, on: !on) } label: {
                Image(systemName: "wand.and.sparkles")
                    .symbolVariant(on ? .fill : .none)
            }
            .tint(on ? Theme.accent : nil)
            .accessibilityLabel(label)
            .accessibilityAddTraits(on ? .isSelected : [])
            .help(label)
        }
    }
}

/// The page menu both web screens share: reload, share, Safari and text size.
private struct PageActions: View {
    let site: SchoolSite
    @Environment(WebRouter.self) private var web
    @AppStorage(SchoolBrowserHost.textScaleKey) private var textScale = 115

    var body: some View {
        Menu {
            Button(t("common.reload"), systemImage: "arrow.clockwise") { web.reload(site) }
            if let url = web.url(site) {
                ShareLink(item: url) { Label(t("common.share"), systemImage: "square.and.arrow.up") }
                Link(destination: url) { Label(t("common.openInBrowser"), systemImage: "safari") }
            }
            Picker(selection: $textScale) {
                ForEach(SchoolBrowserHost.textScales, id: \.self) { Text(verbatim: "\($0)%").tag($0) }
            } label: {
                Label(t("web.pageZoom"), systemImage: "textformat.size")
            }
            .pickerStyle(.menu)
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .onChange(of: textScale) { _, percent in web.browser.setTextScale(percent) }
    }
}

/// What the site picker offers: the ウェブ tab's sites, then page actions.
enum SitePick: Hashable {
    case site(SchoolSite)
    case reload
    case openInBrowser
}

extension WebRouter {
    /// Runs a picker choice on the ウェブ tab's page.
    func perform(_ pick: SitePick) {
        switch pick {
        case let .site(site): choose(site)
        case .reload: reload(tabSite)
        case .openInBrowser:
            if let url = self.url(tabSite) { UIApplication.shared.open(url) }
        }
    }
}

/// The site picker's rows: one per site in `WebRouter.tabSites` (the shown one
/// checked), a divider, then 再読み込み and ブラウザで開く. The same buttons fill
/// the tab's long-press panel and the workstation rail row's context menu, where
/// the menu draws them itself and ignores the panel's styling.
struct SitePickerRows: View {
    /// The row under the finger during a press-and-slide.
    var highlighted: SitePick?
    /// Receives each row's frame in window coordinates, for hit-testing the finger.
    var report: ((SitePick, CGRect) -> Void)?
    let pick: (SitePick) -> Void
    @Environment(WebRouter.self) private var web

    var body: some View {
        ForEach(WebRouter.tabSites, id: \.self) { site in
            row(.site(site), WebRouter.name(site), icon: site == web.tabSite ? "checkmark" : nil)
        }
        Divider()
        row(.reload, t("common.reload"), icon: "arrow.clockwise")
        if web.url(web.tabSite) != nil {
            row(.openInBrowser, t("common.openInBrowser"), icon: "safari")
        }
    }

    private func row(_ choice: SitePick, _ title: String, icon: String?) -> some View {
        TabPressRow(choice: choice, title: title, icon: icon, highlighted: highlighted, report: report, pick: pick)
    }
}

/// The ウェブ tab item's long press (`TabItemPress`).
typealias SitePickerPress = TabItemPress<SitePick>

/// A school page pushed from a course or assignment, with the system back
/// button and title; back and forward sit in the bottom toolbar, share and
/// Safari in the page menu as on the ウェブ tab, and a pull reloads.
struct WebPageScreen: View {
    let page: WebRouter.PushedPage
    @Environment(WebRouter.self) private var web
    @Environment(InboxModel.self) private var inbox
    /// This screen's own surface for Core, so a page leaving late changes
    /// nothing for the next one.
    @State private var surface = "web-page-" + UUID().uuidString

    var body: some View {
        ZStack {
            SiteWebView(
                site: page.site,
                surface: surface,
                host: web.browser,
                revision: web.attachRevision,
                refresh: { web.reload(page.site) }
            )
            SignInCover(site: page.site)
            if let id = page.uploadId, let failed = inbox.failedUpload, failed.id == id {
                WebProblem(text: failed.text, retry: { inbox.retryUpload(id) })
            } else if let error = web.error {
                WebProblem(text: error, dismiss: web.dismissError)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { PageBars(site: page.site) }
        .background(Theme.bg)
        .navigationTitle(page.title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                StylesButton(site: page.site)
                PageActions(site: page.site)
            }
            ToolbarItemGroup(placement: .bottomBar) {
                Button { web.back(page.site) } label: { Image(systemName: "chevron.backward") }
                    .accessibilityLabel(t("common.previousPage"))
                    .disabled(web.pages[page.site]?.back != true)
                Spacer()
                Button { web.forward(page.site) } label: { Image(systemName: "chevron.forward") }
                    .accessibilityLabel(t("common.nextPage"))
                    .disabled(web.pages[page.site]?.forward != true)
            }
        }
        .onAppear { web.open(page.site, surface: surface, entry: page.target.map { .return(url: $0) } ?? .resume) }
        .task(id: page.uploadId) {
            if let id = page.uploadId { await inbox.waitForUpload(id, web: web) }
        }
        .onDisappear {
            if let id = page.uploadId {
                web.cancelHandIn(id)
                inbox.closeUpload(id)
            }
            web.leave(surface)
        }
    }
}

/// What sits between the navigation bar and the page, outside the school
/// page, all from Core's page of the site: the account being signed in by hand
/// with its Cancel, the close bar of a popup the page opened over itself, a load that failed, and Core's one-time note that a
/// reload opened again without resending a form. A sign-in Core runs or
/// stopped, and the saved account's card, are over the page (`SignInCover`).
private struct PageBars: View {
    let site: SchoolSite
    @Environment(WebRouter.self) private var web

    /// What the notice says when a page did not load.
    private static func failureText(_ reason: LoadFailure) -> String {
        switch reason {
        case .offline: "web.thisPageCouldNotBe"
        case .hostNotFound: "web.thisPageCouldNotBeOpened"
        case .unreachable: "web.thisPageCouldNotBeOpenedIts"
        case .insecure: "web.thisPageCouldNotBeOpenedThe"
        case .cleartext: "web.thisPageUsesAnUnencrypted"
        default: "web.thisPageCouldNotBeOpened2"
        }
    }

    var body: some View {
        let popups = web.pages[site]?.popups ?? 0
        let signingIn = web.pages[site].flatMap { $0.byHand && $0.access == nil ? $0.account : nil }
        VStack(spacing: 0) {
            if let signingIn {
                HStack {
                    Label(
                        t("web.signIn.byHand", ["account": SignInCover.name(signingIn)]),
                        systemImage: "person.crop.circle"
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    Spacer()
                    Button(t("common.cancel")) { web.closePopup(site) }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
                .padding(.horizontal)
                .padding(.vertical, Theme.space4)
                Divider()
            }
            if popups > 0 {
                HStack {
                    Label(t("web.popupWindow"), systemImage: "macwindow.on.rectangle")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button(t("web.closeWindow")) { web.closePopup(site) }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
                .padding(.horizontal)
                .padding(.vertical, Theme.space4)
                Divider()
            }
            if let otp = web.pages[site]?.otp {
                OtpEnrollmentNotice(otp: otp)
                Divider()
            }
            if let failure = web.failure(site) {
                failed(failure)
                Divider()
            }
            if let note = web.notes[site] {
                Self.label(note.notice)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal)
                    .padding(.vertical, Theme.space4)
                Divider()
            }
        }
        .background(.bar)
        .animation(.default, value: popups)
        .animation(.default, value: signingIn)
        .animation(.default, value: web.failure(site))
        .animation(.default, value: web.notes[site])
    }

    private static func label(_ notice: SchoolWebNotice) -> Label<Text, Image> {
        switch notice {
        case .reopened: Label(t("web.reopenedThisPageWithoutSending"), systemImage: "arrow.clockwise")
        }
    }

    private func failed(_ failure: SchoolWebFailure) -> some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            Label(t(Self.failureText(failure.reason)), systemImage: "exclamationmark.triangle")
                .font(.subheadline)
                .symbolRenderingMode(.multicolor)
            HStack {
                if let url = failure.url.flatMap(URL.init(string:)) {
                    if failure.reason != .cleartext {
                        Button(t("common.retry")) { web.retry(site) }
                    }
                    Button(t("common.openInBrowser")) { UIApplication.shared.open(url) }
                }
                Spacer()
                Button { web.dismissFailure(site) } label: { Image(systemName: "xmark") }
                    .accessibilityLabel(t("common.close"))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal)
        .padding(.vertical, Theme.space4)
    }
}

/// What Core puts over a site's view (slotledger hhdakh): the sign-in panel in
/// the page's place, or the saved account's card at the bottom edge, above the
/// keyboard.
private struct SignInCover: View {
    let site: SchoolSite
    @Environment(WebRouter.self) private var web
    @Environment(Navigator.self) private var navigator
    /// The page the card was closed on, with its site (the Web tab shows one
    /// site after another here): it stays a small button there.
    @State private var closedOn: (site: SchoolSite, url: String)?

    var body: some View {
        let page = web.pages[site]
        if let access = page?.access {
            panel(access, account: page?.account)
        } else if page?.signIn == true, let account = page?.account {
            card(account, closed: closedOn.map { $0.site == site && $0.url == page?.url } ?? false)
                .padding(Theme.gutter)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
    }

    private func panel(_ access: SchoolWebAccess, account: SchoolAuthProfile?) -> some View {
        let look = Self.look(access)
        return VStack(spacing: Theme.space4) {
            ZStack {
                Circle().fill(look.soft)
                if look.busy {
                    ProgressView().tint(look.tone)
                } else {
                    Image(systemName: look.icon).font(.title3).foregroundStyle(look.tone)
                }
            }
            .frame(width: 44, height: 44)
            Text(look.title)
                .font(.rowTitle.weight(.semibold))
                .foregroundStyle(Theme.ink)
                .multilineTextAlignment(.center)
            if let time = look.time {
                Text(time)
                    .font(.note.weight(.semibold))
                    .foregroundStyle(look.tone)
                    .padding(.horizontal, Theme.space5)
                    .padding(.vertical, Theme.space1)
                    .background(look.soft, in: RoundedRectangle(cornerRadius: Theme.radiusChip))
            }
            VStack(spacing: Theme.space2) {
                if case .problem(_, _, _, let action) = access {
                    if action == .updatePassword, let account {
                        Button(t("web.signIn.updatePassword")) {
                            navigator.tab = .settings
                            navigator.push(SettingsRoute.account(account))
                        }
                        .buttonStyle(.borderedProminent)
                    } else if action == .retry {
                        Button(t("common.retry")) { web.reload(site) }
                            .buttonStyle(.bordered)
                    }
                }
                Button(t("web.signIn.manual")) { web.cancelSignIn(site) }
                    .buttonStyle(.borderless)
            }
            .padding(.top, Theme.space2)
        }
        .padding(Theme.space8)
        .frame(maxWidth: 340)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusPanel))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusPanel).stroke(Theme.line))
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.surface2)
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private func card(_ account: SchoolAuthProfile, closed: Bool) -> some View {
        if closed {
            Button { closedOn = nil } label: {
                Image(systemName: "person.crop.circle")
                    .font(.title3)
                    .foregroundStyle(Theme.accent)
                    .frame(width: 44, height: 44)
                    .background(Theme.accentSoft, in: Circle())
            }
            .accessibilityLabel(t("web.signIn.oneTap"))
        } else {
            HStack(spacing: Theme.space4) {
                Image(systemName: "person.crop.circle")
                    .font(.title3)
                    .foregroundStyle(Theme.accent)
                Button { web.reload(site) } label: {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(t("web.signIn.oneTap")).font(.rowTitle.weight(.semibold))
                        Text(Self.name(account)).font(.note).foregroundStyle(Theme.muted)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.plain)
                Button { closedOn = web.pages[site]?.url.map { (site, $0) } } label: {
                    Image(systemName: "xmark").foregroundStyle(Theme.muted)
                }
                .accessibilityLabel(t("common.close"))
            }
            .padding(.horizontal, Theme.space6)
            .padding(.vertical, Theme.space4)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusPanel))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusPanel).stroke(Theme.line))
            .shadow(color: .black.opacity(0.10), radius: 6, y: 2)
        }
    }

    static func name(_ account: SchoolAuthProfile) -> String {
        switch account {
        case .science: t("settings.registry.scienceTokyoAccount")
        case .tokyoTech: t("settings.registry.tokyoTechAccount")
        }
    }

    /// Who acts, as the desktop's panel shows it: the app signing in
    /// (accent), nobody until a time (warn), or the person (danger).
    private struct Look {
        var tone: Color
        var soft: Color
        var icon = "person.crop.circle"
        var busy = false
        var title: String
        var time: String?
    }

    private static func look(_ access: SchoolWebAccess) -> Look {
        switch access {
        case .signingIn:
            return Look(tone: Theme.accent, soft: Theme.accentSoft, busy: true,
                        title: t("web.signIn.signingIn"))
        case let .problem(problem, title, time, _):
            let waits = problem == .unreachable
            let icon = switch problem {
            case .unreachable: "clock"
            case .rejected: "key"
            case .storage: "exclamationmark.circle"
            case .stillSignIn: "person.crop.circle"
            }
            return Look(tone: waits ? Theme.warn : Theme.danger,
                        soft: waits ? Theme.warnSoft : Theme.dangerSoft,
                        icon: icon, title: t(title),
                        time: time.map { SyncText.waits("schoolSession.retryWhen", until: $0) })
        }
    }
}

/// A problem over the page: the app's problem banner, at the top edge under
/// the page bars, where it covers the least of the page and can be closed.
private struct WebProblem: View {
    let text: String
    var dismiss: (() -> Void)? = nil
    var retry: (() -> Void)? = nil

    var body: some View {
        ProblemBanner(text: text, dismiss: dismiss, retry: retry)
            .padding(.horizontal, Theme.gutter)
            .padding(.top, Theme.space6)
            .frame(maxHeight: .infinity, alignment: .top)
    }
}
