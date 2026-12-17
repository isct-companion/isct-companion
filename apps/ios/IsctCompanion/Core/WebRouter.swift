import Foundation
import IsctCore
import Observation
import UIKit

/// School screens send their presentation intents to Core. The host holds
/// their resident views, and Core publishes the page shown by each site.
@MainActor
@Observable
final class WebRouter {
    /// Sites in the ウェブ tab's picker, in order.
    static let tabSites: [SchoolSite] = [.sciencePortal, .scienceLms, .kyomu, .tokyoPortal, .tokyoMail, .library, .tsubame]

    /// Where the site the ウェブ tab opens on is kept on this device (設定 › ウェブ).
    static let firstSiteKey = "web.firstSite"

    /// The site the ウェブ tab opens on at launch.
    static var firstSite: SchoolSite {
        get { tabSites.first { wireName($0) == UserDefaults.standard.string(forKey: firstSiteKey) } ?? .scienceLms }
        set { UserDefaults.standard.set(wireName(newValue), forKey: firstSiteKey) }
    }

    private(set) var tabSite: SchoolSite = WebRouter.firstSite
    @ObservationIgnored var tabSurface = "web-tab-" + UUID().uuidString
    private(set) var error: String?
    /// Bumped when Core presents a surface or a view appears, so containers
    /// re-check what they hold.
    private(set) var attachRevision = 0
    private(set) var downloads: [URL] = []
    /// The page the person sees of each site: the higher `revision` of Core's
    /// `school-web-page` and its `schoolWebPage` snapshot.
    private(set) var pages: [SchoolSite: SchoolWebPage] = [:]
    /// A one-time note from Core about the page (`school-web-notice`), shown
    /// for a while: a reload opened again without resending a form.
    private(set) var notes: [SchoolSite: Note] = [:]
    /// The failed load the person closed for each site, hidden until Core's
    /// notice changes.
    private var dismissed: [SchoolSite: SchoolWebFailure] = [:]
    @ObservationIgnored weak var session: Session?
    @ObservationIgnored let browser: SchoolBrowserHost

    init(browser: SchoolBrowserHost) {
        self.browser = browser
        browser.onOpenExternal = { url in UIApplication.shared.open(url) }
        browser.onDownload = { [weak self] file in self?.downloads.append(file) }
        browser.onPresentationChanged = { [weak self] in self?.attachRevision += 1 }
        browser.onDownloadError = { [weak self] error in self?.error = AppModel.describe(error) }
    }

    /// `id` tells two notes apart, so one's timer never clears the next.
    struct Note: Equatable {
        let notice: SchoolWebNotice
        let id = UUID()
    }

    /// A page pushed from context (course → LMS, assignment → submission).
    struct PushedPage: Identifiable, Hashable {
        let site: SchoolSite
        let target: String?
        let title: String
        var uploadId: String? = nil
        var id: String { uploadId ?? "\(site)-\(target ?? "")" }
    }

    /// The ウェブ tab shows `site`, restoring its last page.
    func showTab(_ site: SchoolSite) {
        tabSite = site
        open(site, surface: tabSurface, entry: .resume)
    }

    func open(_ site: SchoolSite, surface: String, entry: SchoolWebEntry) {
        guard let session else { return }
        do {
            _ = try session.openSchool(site: site, surface: surface, entry: entry)
            error = nil
            Task { await readPage(site) }
        } catch { self.error = AppModel.describe(error) }
    }

    func leave(_ surface: String) { try? session?.leaveSchool(surface: surface) }

    func showUnsigned(_ site: SchoolSite) {
        tabSite = site
        open(site, surface: tabSurface, entry: .unsigned)
    }

    func showOtpSetup(username: String) {
        tabSite = .sciencePortal
        open(tabSite, surface: tabSurface, entry: .otpSetup(username: username))
    }

    func otpIntent(_ otp: SchoolOtpEnrollment, _ intent: SchoolOtpIntent) {
        guard let session else { return }
        Task {
            do { _ = try await session.schoolOtpIntent(id: otp.id, intent: intent).value() }
            catch { self.error = AppModel.describe(error) }
        }
    }

    /// Tapping the bottom Web tab again, or re-selecting the open site,
    /// opens the site's start page.
    func goHome(_ site: SchoolSite) {
        tabSite = site
        if let url = try? schoolStartUrl(site: site) { open(site, surface: tabSurface, entry: .go(url: url)) }
    }

    func choose(_ site: SchoolSite) {
        if site == tabSite, browser.webView(for: site) != nil {
            goHome(site)
        } else {
            showTab(site)
        }
    }

    /// Core's `schoolWebPage` snapshot of `site`. Events are already
    /// streaming, so whichever of the two is newer wins.
    private func readPage(_ site: SchoolSite) async {
        guard let session, case let .schoolWebPage(page)? = try? await session.schoolWebPage(site: site).value()
        else { return }
        adopt(page)
    }

    /// Keeps `page` unless a newer one of its site is already here.
    private func adopt(_ page: SchoolWebPage) {
        if let held = pages[page.site], held.revision >= page.revision { return }
        pages[page.site] = page
        if let closed = dismissed[page.site], closed != page.notice { dismissed[page.site] = nil }
    }

    /// The pages read before the event stream lost events, read again.
    func refreshPages() {
        for site in pages.keys { Task { await readPage(site) } }
    }

    /// The failed load the web screen shows for `site`, unless the person
    /// closed it.
    func failure(_ site: SchoolSite) -> SchoolWebFailure? {
        guard let notice = pages[site]?.notice, notice != dismissed[site] else { return nil }
        return notice
    }

    /// The address of the page the person sees, for Share and Open in browser.
    func url(_ site: SchoolSite) -> URL? {
        pages[site]?.url.flatMap(URL.init(string:))
    }

    func dismissDownload() {
        guard !downloads.isEmpty else { return }
        let file = downloads.removeFirst()
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }

    func cancelHandIn(_ id: String) { try? session?.cancelHandIn(id: id) }

    /// Closes the popup in front of `site`'s page, or leaves the sign-in by
    /// hand in its place.
    func closePopup(_ site: SchoolSite) { browser.closeFrontPopup(site) }

    /// Loads a failed page again, in the page the person sees. The notice
    /// stays until Core hears how it went.
    func retry(_ site: SchoolSite) {
        guard let url = failure(site)?.url.flatMap(URL.init(string:)) else { return }
        browser.retry(site, url: url)
    }

    func dismissFailure(_ site: SchoolSite) { dismissed[site] = pages[site]?.notice }

    /// The person closed the opening or download error.
    func dismissError() { error = nil }

    /// Core's `school-web-page` and `school-web-notice`.
    func receive(_ name: String, payload: String) {
        switch name {
        case "school-web-page":
            if let page = try? decodeSchoolWebPage(payload: payload) { adopt(page) }
        case "school-web-notice":
            guard let row = (try? JSONSerialization.jsonObject(with: Data(payload.utf8))) as? [String: Any],
                let site = Self.site(row["site"] as? String)
            else { return }
            let notice: SchoolWebNotice
            switch row["kind"] as? String {
            case "reopened": notice = .reopened(url: row["url"] as? String ?? "")
            default: return
            }
            let note = Note(notice: notice)
            notes[site] = note
            Task {
                try? await Task.sleep(for: .seconds(6))
                if notes[site] == note { notes[site] = nil }
            }
        default:
            break
        }
    }

    /// "Cancel, I'll sign in myself" while Core signs `site`'s view in.
    func cancelSignIn(_ site: SchoolSite) { _ = try? session?.cancelSchoolSignIn(site: site) }

    /// The page's styles switch (`SchoolWebPage.styles`): Core turns this
    /// device's styles for the page's site on or off, the same setting as in
    /// Settings, and reloads the open pages of that site.
    func setStyles(_ site: SchoolSite, on: Bool) {
        guard let session else { return }
        Task {
            do { _ = try await session.setSchoolPageStyles(site: site, on: on).value() }
            catch { self.error = t("web.siteStylesCouldNotBeChanged") }
        }
    }

    func back(_ site: SchoolSite) { _ = try? session?.backSchool(site: site) }
    func forward(_ site: SchoolSite) { _ = try? session?.forwardSchool(site: site) }
    func reload(_ site: SchoolSite) { _ = try? session?.reloadSchool(site: site) }

    static func name(_ site: SchoolSite) -> String {
        switch site {
        case .sciencePortal: return t("webRouter.portal")
        case .scienceLms: return "LMS"
        case .kyomu: return t("webRouter.kyomuWeb")
        case .tokyoMail: return t("webRouter.mail")
        case .library: return t("webRouter.library")
        case .tokyoPortal: return t("webRouter.tokyoTechPortal")
        case .tsubame: return "TSUBAME"
        case .syllabus: return t("common.syllabus")
        case .studyGuide: return t("webRouter.studyGuide")
        }
    }

    private static func site(_ wire: String?) -> SchoolSite? {
        [SchoolSite.sciencePortal, .scienceLms, .tokyoPortal, .tokyoMail, .kyomu, .library, .tsubame, .syllabus, .studyGuide]
            .first { wireName($0) == wire }
    }

    /// Core's wire name for a site (`SchoolSite` serde names).
    static func wireName(_ site: SchoolSite) -> String {
        switch site {
        case .sciencePortal: "science-portal"
        case .scienceLms: "science-lms"
        case .tokyoPortal: "tokyo-portal"
        case .tokyoMail: "tokyo-mail"
        case .kyomu: "kyomu"
        case .library: "library"
        case .tsubame: "tsubame"
        case .syllabus: "syllabus"
        case .studyGuide: "study-guide"
        }
    }
}
