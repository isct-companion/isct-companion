import BackgroundTasks
import Foundation
import IsctCore
import Network
import Observation
import SwiftUI

/// The shell's one owner of the Core session. It renders Core read models,
/// forwards intents and reports lifecycle facts; every decision about what is
/// due, grouped or shown stays in Core.
@MainActor
@Observable
final class AppModel {
    enum Status: Equatable {
        case opening
        case ready
        case failed(String)
    }

    private(set) var status: Status = .opening
    private(set) var today: TodayView?
    let notices = AppNotices()
    private(set) var announcements: AnnouncementsView?
    private(set) var board: AssignmentBoard?
    private(set) var currentTerm: String?
    private(set) var allTerms: [String] = []
    private(set) var periods: [TeachingPeriod] = []
    /// Course id → Core's display colour, identical on every surface.
    private(set) var colors: [String: String] = [:]
    /// The settings the screens show, typed (`WorkspaceQuery.preferences`).
    private(set) var preferences: Preferences? {
        didSet { Localizer.shared.use(preferences?.locale) }
    }
    private(set) var credentials: SchoolCredentialStatus?
    /// Core's school sign-in read model: each account's state, why it is
    /// stuck, when Core tries again, maintenance. The higher `revision` wins.
    private(set) var schoolSessions: SchoolSessionSnapshot?
    /// Core's sync planner: what runs, waits or failed, and when each source
    /// was last read. Rendered as is; Core decides what is due and when.
    private(set) var syncSnapshot: SyncSnapshot?
    /// Undo for the last change that offers one (a hide, a lesson change).
    private(set) var undo: UndoAction?
    /// Why the records most pages show (`today`, `board`, …) could not be read
    /// again; they keep what they had.
    private(set) var readFailure: String?
    /// Cells read so far by a running Matrix scan, from Core's `ocr-progress`.
    private(set) var ocrProgress = 0
    private var ocrOperation: UInt64?
    /// Bumped whenever a commit may have changed what a screen shows. Open
    /// screens then ask `answer`, which reads Core again only when a commit
    /// touched what that screen read.
    private(set) var contentRevision = 0
    @ObservationIgnored private(set) lazy var backup = CloudBackup(
        clockWarning: { [weak self] in self?.notices.show(t("settings.backup.clockSkew")) },
        session: { [weak self] in self?.session },
        refreshWorkspace: { [weak self] in
            await self?.refresh()
        }
    )
    /// A newer release on the App Store, shown in Settings.
    private var update: AppUpdate?
    var availableUpdate: AppRelease? { update?.release }
    /// A release a check of its own found, offered once over the page.
    var updateOffer: AppRelease?
    /// The ScienceTokyoExam account and its upload: an `Account` answer, then
    /// Core's `exam-account` events.
    private(set) var examAccount: ExamAccount?
    /// A check the person started found nothing newer.
    var upToDate: Bool { update?.upToDate == true }
    var updateCheckFailed: Bool { update?.checkFailed == true }
    private(set) var checkingUpdate = false

    let browser = SchoolBrowserHost()
    let web: WebRouter
    private(set) var session: Session?
    private let dashboardReads = ScheduleReads()
    let timetableWeeks = TimetableWeeks()
    @ObservationIgnored private var pendingSessionMark: Task<Void, Never>?
    /// Core's digests of the dashboard's views as shown, by query.
    @ObservationIgnored private var dashboardHashes: [String] = []
    /// What the share extension last received (`SharedInbox.writeChoices`).
    @ObservationIgnored private var sharedChoices: SharedInbox.Choices?
    /// Core's answers to the screens' queries, until Core says what they read
    /// changed (`approach/frontend-query-cache`, as the desktop's query
    /// cache): a screen asks again only when one of its own reads moved.
    @ObservationIgnored private var answers: [String: Answer] = [:]
    /// The one timer for Core's next deadline (`WakeDirective`).
    private var deadlineTask: Task<Void, Never>?
    private var directive: WakeDirective?
    private var opening: Task<Void, Never>?
    private let network = NWPathMonitor()
    private var networkState: SyncNetwork = .unknown
    private var powerObserver: NSObjectProtocol?

    init() {
        web = WebRouter(browser: browser)
        browser.onNativeDialog = { [weak notices] id, open in notices?.setFlow(id, open) }
        Self.shared = self
    }

    /// The model the processing task the app registers at launch reaches.
    nonisolated(unsafe) static weak var shared: AppModel?

    /// First launch: no school account configured yet.
    var needsAccount: Bool {
        guard let credentials else { return false }
        return credentials.science.availability == .notConfigured
            && credentials.tokyoTech.availability == .notConfigured
    }

    /// One school account's session, as Core last reported it.
    func profileSession(_ profile: SchoolAuthProfile) -> SchoolProfileSession? {
        profile == .science ? schoolSessions?.profiles.science : schoolSessions?.profiles.tokyoTech
    }

    /// One of Core's sync sources.
    func syncSource(_ source: SyncSource) -> SourceView? {
        syncSnapshot?.sources.first { $0.source == source }
    }

    /// Tells Core's planner a fact or an intent; it never waits for a read.
    func retrySync(_ plan: RetryPlan) {
        for scope in plan.scopes { syncHint(.refresh(scope: scope)) }
    }

    func syncHint(_ hint: Hint) {
        _ = try? session?.syncHint(hint: hint)
    }

    // MARK: Lifecycle

    /// Opens the session once; the scene and a background refresh both call
    /// this, and the later caller waits for the first.
    func start() async {
        if opening == nil { opening = Task { await open() } }
        await opening?.value
    }

    private func open() async {
        do {
            let support = try FileManager.default.url(
                for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            let data = support.appendingPathComponent("core", isDirectory: true)
            let files = support.appendingPathComponent("files", isDirectory: true)
            for directory in [data, files] {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            }
            // iCloud uses the device's account, so it needs no separate sign-in;
            // Google Drive signs in through `BrowserAuthentication`, and Core reads its
            // saved authorization itself.
            #if ISCT_NO_ICLOUD
            // Personal-team builds carry no iCloud entitlement, and CKContainer
            // traps without it.
            let cloud: NativeCloud? = nil
            let icloud: [CloudProvider] = []
            #else
            // A sideloaded build may lack the container (CloudKitStore.available).
            let cloud: NativeCloud? = CloudKitStore.available ? CloudKitStore() : nil
            let icloud: [CloudProvider] = cloud == nil ? [] : [.icloud]
            #endif
            let inFront = UIApplication.shared.applicationState != .background
            let config = SessionConfig(
                dataDirectory: data.path, filesDirectory: files.path,
                appVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "",
                initialNetwork: .unknown, startSuspended: !inFront,
                cloudProviders: icloud + [.googleDrive], authorizedCloudProviders: icloud,
                deviceName: UIDevice.current.name)
            let session = try await Session.open(
                config: config, vault: KeychainVault(), browser: browser, webCookies: WebCookieSeed(),
                platform: .ios(
                    cloud: cloud, webAuth: BrowserAuthentication(),
                    googleClientId: Bundle.main.object(forInfoDictionaryKey: "IsctGoogleClientID") as? String))
            if let widgets = WidgetStorage() {
                try session.attachWidgets(port: widgets)
            }
            try session.attachOwnerCheck(port: OwnerCheck())
            try session.attachReminderPort(port: NotificationScheduler(session: session))
            self.session = session
            let stream = try session.subscribe()
            Task { await self.listen(stream) }
            // The web screen reads page snapshots only once events stream.
            web.session = session
            await refresh()
            await refreshAccounts()
            await refreshSyncSnapshot()
            await backup.refresh()
            status = .ready
            watchNetwork()
            watchPowerSaver()
            // A background refresh can launch the app without a scene in front.
            let foreground = UIApplication.shared.applicationState != .background
            syncHint(foreground ? .foreground : .background)
            if foreground && !inFront { try? session.resume() }
            if !foreground && inFront { try? session.suspend() }
            if let directive = try? session.wakeDirective() { apply(directive) }
            session.startAppUpdates()
        } catch {
            status = .failed(Self.describe(error))
        }
    }

    func refreshWidgets() {
        try? session?.refreshWidgets()
    }

    func refreshReminders() {
        try? session?.refreshReminderPort()
    }

    func widgetRoute(_ url: URL) async throws -> WidgetRoute? {
        guard let session else { return nil }
        return try await session.answer { try await $0.widgetRoute(url: url.absoluteString) }
    }

    func scenePhase(_ phase: ScenePhase) {
        guard let session else { return }
        switch phase {
        case .active:
            try? session.resume()
            syncHint(.foreground)
            armDeadline()
            scheduleRefresh(force: true)
        case .background:
            deadlineTask?.cancel()
            deadlineTask = nil
            syncHint(.background)
            try? session.suspend()
            scheduleBackgroundWork()
        default:
            break
        }
    }

    /// Takes Core's directive, unless an older one: the in-front timer and
    /// the OS background requests follow it.
    private func apply(_ next: WakeDirective) {
        if let directive, directive.revision >= next.revision { return }
        directive = next
        if UIApplication.shared.applicationState != .background {
            armDeadline()
        } else {
            scheduleBackgroundWork()
        }
    }

    /// One task sleeps until the directive's deadline and tells Core; the
    /// next directive arms it again. Only while in front: out of front the
    /// OS gives Core its opportunities.
    private func armDeadline() {
        deadlineTask?.cancel()
        deadlineTask = nil
        guard let session, let directive, let at = directive.at else { return }
        let revision = directive.revision
        deadlineTask = Task {
            do {
                while !Task.isCancelled {
                    let wait = try wakeDelayMs(at: at)
                    if wait == 0 { break }
                    try await Task.sleep(for: .milliseconds(wait))
                }
            } catch { return }
            guard !Task.isCancelled else { return }
            _ = try? session.deadlineReached(revision: revision)
        }
    }

    /// The `BGAppRefreshTask` the scene runs (`IsctCompanionApp`): reads
    /// and cloud sync.
    static let backgroundRefresh = "app.isctcompanion.refresh"
    /// The `BGProcessingTask` registered at launch: Core's local work
    /// (reminder plan, the person's tasks, maintenance), no network needed.
    static let backgroundMaintenance = "app.isctcompanion.maintenance"

    /// Asks iOS for the background opportunities Core's directive names, at
    /// the earliest time each is due. iOS picks when they come.
    func scheduleBackgroundWork() {
        let requests = directive?.background ?? []
        // A kind Core no longer asks for is not left to wake the app.
        if !requests.contains(where: { $0.work == .network }) {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: Self.backgroundRefresh)
        }
        if !requests.contains(where: { $0.work == .local }) {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: Self.backgroundMaintenance)
        }
        for request in requests {
            guard let delay = try? wakeDelayMs(at: request.earliest) else { continue }
            let earliest = Date(timeIntervalSinceNow: Double(delay) / 1000)
            switch request.work {
            case .network:
                let task = BGAppRefreshTaskRequest(identifier: Self.backgroundRefresh)
                task.earliestBeginDate = earliest
                try? BGTaskScheduler.shared.submit(task)
            case .local:
                let task = BGProcessingTaskRequest(identifier: Self.backgroundMaintenance)
                task.earliestBeginDate = earliest
                task.requiresNetworkConnectivity = false
                task.requiresExternalPower = false
                try? BGTaskScheduler.shared.submit(task)
            }
        }
    }

    /// One background refresh: Core reads what it may out of front, signing
    /// in with the saved details when a read needs it, and runs reminders and
    /// iCloud, within the budget iOS gives a refresh. The school web views
    /// stay closed. Cancelling the task ends it early.
    func backgroundRefresh() async {
        _ = await opportunity(budget: 25, network: true)
    }

    /// Expiration can arrive while the session is still opening. Cancel the
    /// task that owns the opportunity, even before it has an operation.
    func backgroundMaintenance(_ task: BGProcessingTask) {
        let work = Task {
            let finished = await opportunity(budget: 60, network: false)
            task.setTaskCompleted(success: finished && !Task.isCancelled)
        }
        task.expirationHandler = { work.cancel() }
    }

    private func opportunity(budget: UInt32, network: Bool) async -> Bool {
        guard !Task.isCancelled else { return false }
        await start()
        guard !Task.isCancelled, let session,
            let operation = try? session.beginBackgroundOpportunity(
                id: UUID().uuidString, budgetSeconds: budget, network: network)
        else { return false }
        let result = await withTaskCancellationHandler {
            try? await operation.awaitResult()
        } onCancel: {
            _ = try? operation.cancel()
        }
        guard !Task.isCancelled else { return false }
        await refresh()
        if let directive = try? session.wakeDirective() { apply(directive) }
        scheduleBackgroundWork()
        guard case let .backgroundOpportunity(finished)? = result else { return false }
        return finished
    }

    private func watchNetwork() {
        network.observeChanges { [weak self] path in
            let state: SyncNetwork =
                path.status != .satisfied ? .offline
                : path.usesInterfaceType(.wifi) ? .wifi
                : path.usesInterfaceType(.cellular) ? .cellular : .unknown
            Task { @MainActor in
                guard let self, self.networkState != state else { return }
                self.networkState = state
                self.syncHint(.network(network: state))
            }
        }
    }

    /// Low Power Mode, which Core's planner reads as a reason to hold
    /// background reads.
    private func watchPowerSaver() {
        syncHint(.powerSaver(on: ProcessInfo.processInfo.isLowPowerModeEnabled))
        powerObserver = NotificationCenter.default.addObserver(
            forName: .NSProcessInfoPowerStateDidChange, object: nil, queue: .main
        ) { [weak self] _ in
            let on = ProcessInfo.processInfo.isLowPowerModeEnabled
            Task { @MainActor in self?.syncHint(.powerSaver(on: on)) }
        }
    }

    private func listen(_ stream: Subscription) async {
        while true {
            do {
                switch try await stream.next() {
                case let .event(_, event):
                    switch event {
                    case let .syncSnapshot(snapshot):
                        apply(snapshot)
                    case let .schoolSession(snapshot):
                        apply(snapshot)
                        await refreshCredentials()
                    case let .ocrProgress(operation, completed, _):
                        if operation == ocrOperation { ocrProgress = Int(completed) }
                    case .cloudSyncState:
                        await backup.refresh()
                    case let .wakeDirective(directive):
                        apply(directive)
                    case let .examAccount(account):
                        examAccount = account
                    case let .appUpdate(update):
                        apply(update)
                    case let .schoolWebPage(page):
                        web.adopt(page)
                    case let .schoolWebNotice(site, notice):
                        web.show(notice, on: site)
                    // No screen here lists finder results; the catalog
                    // changes once per department while it downloads.
                    case .schoolIngest, .schoolDownload, .catalogChanged:
                        break
                    case .workspaceChanged:
                        scheduleRefresh()
                    }
                case .snapshotRequired:
                    try? session?.refreshWidgets()
                    scheduleRefresh(force: true)
                    if let next = try? session?.wakeDirective() { apply(next) }
                    if let update = try? session?.appUpdate() { apply(update) }
                    web.refreshPages()
                    await refreshAccounts()
                    await refreshSyncSnapshot()
                    await backup.refresh()
                    // A missed `exam-account` event: read the account again
                    // once the past-exams page has shown it. Its own task, as
                    // an upload holds the account until it ends.
                    if examAccount != nil { Task { _ = try? await self.examShare(.account) } }
                }
            } catch {
                return
            }
        }
    }

    @discardableResult
    private func scheduleRefresh(force: Bool = false) -> Task<Void, Never>? {
        guard let session else { return nil }
        contentRevision += 1
        if force {
            answers = [:]
            dashboardReads.invalidate()
            timetableWeeks.invalidate()
        } else {
            timetableWeeks.invalidateIfChanged(session)
        }
        return dashboardReads.refresh(session, read: { generation in
            try await self.readDashboard(session, generation: generation)
        }, failed: { self.readFailure = Self.describe($0) })
    }

    func refresh() async { await scheduleRefresh(force: true)?.value }

    private func readDashboard(_ session: Session, generation: Int) async throws {
        let date = AppClock.now
        let now = Self.timestamp(date, fractional: true)
        var result = try await session.answer { try await $0.scheduleQuery(queries: [
                .preferences, .today(now: now),
                .assignmentBoard(now: now, term: nil), .teachingPeriods, .announcements,
              ]) }

        // A new install may have no term for an overview yet.
        var newOverview: WorkspaceOverview?
        if let overview = try? await session.answer({ try await $0.scheduleQuery(queries: [.workspaceOverview(term: "")]) }),
           case let .workspaceOverview(view)? = overview.values.first {
            newOverview = view
            result.reads.append(contentsOf: overview.reads)
        }
        if let boundary = result.values.compactMap({ value -> Date? in
            guard case let .today(view) = value, let raw = view.nextBoundary else { return nil }
            return Self.date(raw)
        }).first, boundary <= AppClock.now { return }
        guard try dashboardReads.accept(result, started: generation, session: session) else { return }
        // No suspension between accepting the snapshot and publishing its views.
        // A view whose digest Core reports unchanged is not set again: every
        // screen that reads it would render again for nothing.
        for (index, value) in result.values.enumerated() {
            if index < dashboardHashes.count, dashboardHashes[index] == result.hashes[index] { continue }
            switch value {
            case let .preferences(value): preferences = value
            case let .today(view): today = view
            case let .assignmentBoard(value): board = value
            case let .teachingPeriods(value): periods = value
            case let .announcements(view): announcements = view
            default: break
            }
        }
        dashboardHashes = Array(result.hashes.prefix(result.values.count))
        readFailure = nil
        // The extension's list follows the board and the interface language;
        // a language change leaves the board's digest as it was.
        if let board {
            let choices = shareChoices(board)
            if choices != sharedChoices {
                SharedInbox.writeChoices(choices)
                sharedChoices = choices
            }
        }
        if let newOverview {
            colors = newOverview.colors
            currentTerm = newOverview.currentTerm
            allTerms = newOverview.allTerms
        }
    }

    func todayBoundaryReached() async {
        dashboardReads.invalidate()
        await scheduleRefresh()?.value
    }

    func refreshAccounts() async {
        guard let session else { return }
        if let snapshot = try? await session.answer({ try await $0.schoolSession() }) {
            apply(snapshot)
        }
        await refreshCredentials()
    }

    private func refreshCredentials() async {
        guard let session else { return }
        if let status = try? await session.answer({ try await $0.credentialStatus() }) {
            credentials = status
        }
    }

    /// A read that started before a newer school session must not replace it.
    func apply(_ snapshot: SchoolSessionSnapshot) {
        if let current = schoolSessions, snapshot.revision <= current.revision { return }
        schoolSessions = snapshot
    }

    /// Reads the 70 Matrix cells from one photo, in row order (A1…J1, A2…).
    func scanMatrix(_ image: Data) async throws -> [MatrixCell] {
        guard let session else { return [] }
        ocrProgress = 0
        let operation = try session.scanMatrix(image: image)
        let id = operation.id()
        ocrOperation = id
        defer { if ocrOperation == id { ocrOperation = nil } }
        guard case let .recognitions(cells) = try await operation.value() else { return [] }
        return cells
    }

    private func refreshSyncSnapshot() async {
        guard let session else { return }
        if let snapshot = try? await session.answer({ try await $0.syncSnapshot() }) {
            apply(snapshot)
        }
    }

    /// A read that started before a newer event must not replace it.
    private func apply(_ snapshot: SyncSnapshot) {
        guard snapshot.generation >= (syncSnapshot?.generation ?? 0) else { return }
        syncSnapshot = snapshot
    }

    /// The Monday the timetable opens on (Core's `TodayView.timetableMonday`):
    /// this week's, or the coming week's on a weekend day this week does not
    /// show; this week's until Core has answered.
    var timetableMonday: Date {
        today.flatMap { Self.date($0.timetableMonday + "T00:00:00+09:00") }
            ?? TimetableScreen.monday(of: AppClock.now)
    }

    /// The week of `monday`; nil when a newer read took this one's place.
    func week(starting monday: Date) async throws -> TimetablePage? {
        guard let session else { throw SdkError.closed }
        return try await timetableWeeks.week(starting: monday, session: session)
    }

    /// A quarter as an iCalendar file, written by Core as the desktop's export.
    func quarterIcs(term: String, scope: CalendarExportScope) async throws -> String {
        let query = WorkspaceQuery.quarterIcs(term: term, scope: scope, generatedAt: Self.timestamp(AppClock.now))
        guard case let .quarterIcs(text) = try await ask(query) else { throw SdkError.unexpected }
        return text
    }

    /// The quarter's courses as Core lists them for the course list.
    func lectureList(_ term: String) async throws -> LectureList {
        let query = WorkspaceQuery.lectureList(term: term, now: Self.timestamp(AppClock.now))
        guard case let .lectureList(view) = try await held("lectureList/\(term)", query) else { throw SdkError.unexpected }
        return view
    }

    func examShare(_ action: ExamAction) async throws -> ExamAnswer {
        guard let session else { throw SdkError.closed }
        let answer = try await session.answer { try await $0.examShare(action: action) }
        if case let .account(account) = answer { examAccount = account }
        return answer
    }

    func examCourses() async throws -> ExamCourseList {
        guard case let .examCourses(list) = try await held("examCourses", .examCourses) else { throw SdkError.unexpected }
        return list
    }

    /// One quarter's assignments as Core groups them, for 授業's 課題.
    func board(term: String) async throws -> AssignmentBoard {
        let query = WorkspaceQuery.assignmentBoard(now: Self.timestamp(AppClock.now), term: term)
        guard case let .assignmentBoard(board) = try await held("board/\(term)", query) else { throw SdkError.unexpected }
        return board
    }

    /// The last axis Core gave, so a timetable draws its rows at once.
    var lastTimetableAxis: TimetableAxis?

    /// A course's page as of now: exams already over are left out.
    func courseDetail(_ id: String) async throws -> CourseDetail {
        let query = WorkspaceQuery.courseDetail(courseId: id, now: Self.timestamp(AppClock.now))
        guard case let .courseDetail(detail) = try await held("courseDetail/\(id)", query) else { throw SdkError.unexpected }
        return detail
    }

    /// A course's LMS content lesson by lesson; nil once the course is gone.
    func courseContent(_ id: String) async throws -> CourseContent? {
        let query = WorkspaceQuery.courseContent(courseId: id, now: Self.timestamp(AppClock.now))
        guard case let .courseContent(content) = try await held("courseContent/\(id)", query) else { throw SdkError.unexpected }
        return content
    }

    /// One assignment with its LMS text and files, for the in-app page; nil
    /// once it is gone.
    func assignmentDetail(_ id: String) async throws -> AssignmentDetail? {
        let query = WorkspaceQuery.assignmentDetail(assignmentId: id)
        guard case let .assignmentDetail(detail) = try await held("assignmentDetail/\(id)", query) else { throw SdkError.unexpected }
        return detail
    }

    /// The class-days editor's preview: the course's class days as `draft`
    /// would leave them, numbered, without writing (Core's `ClassDays`).
    /// With `edit`, Core makes that change first and the view carries the
    /// next draft.
    func classDays(_ courseId: String, draft: ClassDayDraft, edit: ClassDayEdit? = nil) async throws -> ClassDaysView {
        let query = WorkspaceQuery.classDays(
            courseId: courseId, now: Self.timestamp(AppClock.now), draft: draft, edit: edit)
        guard case let .classDays(view) = try await ask(query) else { throw SdkError.unexpected }
        guard let view else { throw Self.courseGone }
        return view
    }

    /// A deadline's countdown as of now; nil when it cannot be had, and the
    /// chip keeps what it shows until its list is read again.
    func deadlineDisplay(at: String) async -> TaskDeadlineView? {
        let query = WorkspaceQuery.deadlineDisplay(at: at, now: Self.timestamp(AppClock.now, fractional: true))
        guard case let .deadlineDisplay(display)? = try? await ask(query) else { return nil }
        return display
    }

    /// The academic year (April–March) a date belongs to.
    func academicYear(of date: Date) async throws -> Int32 {
        let query = WorkspaceQuery.academicYears(date: Self.civil(date), selectedYear: 0)
        guard case let .academicYears(index) = try await ask(query) else { throw SdkError.unexpected }
        return index.currentYear
    }

    /// Every week of an academic year with its quarter, for the timetable picker.
    func timetableYear(_ year: Int32) async throws -> TimetableYear {
        guard case let .timetableYear(view) = try await held("timetableYear/\(year)", .timetableYear(year: year))
        else { throw SdkError.unexpected }
        return view
    }

    /// What an item or link of the course `courseId` opens as; a file is
    /// downloaded (or reused) through the signed-in LMS session.
    func openMaterial(courseId: String, source: String) async throws -> IsctCore.Material {
        guard let session else { throw SdkError.closed }
        return try await session.answer {
            try await $0.openMaterial(courseId: courseId, source: source, download: true, readText: false, limit: nil)
        }
    }

    /// A picture in the course's text, from the course folder or downloaded
    /// within Core's automatic download limit.
    func loadPicture(courseId: String, source: String) async throws -> IsctCore.Material {
        guard let session else { throw SdkError.closed }
        return try await session.answer { try await $0.loadPicture(courseId: courseId, source: source) }
    }

    private static var courseGone: SdkError { SdkError(.conflict, "The course is no longer there.") }

    /// Core's answer to one query, read each time.
    private func ask(_ query: WorkspaceQuery) async throws -> WorkspaceQueryResult {
        guard let session else { throw SdkError.closed }
        let result = try await session.answer { try await $0.scheduleQuery(queries: [query]) }
        guard let value = result.values.first else { throw SdkError.unexpected }
        return value
    }

    /// One of Core's answers a screen holds (`answers`).
    private struct Answer {
        let value: WorkspaceQueryResult
        let reads: [WorkspaceChange]
        let seq: UInt64
        let hash: String
        /// When it changes with time alone (Core's `validUntil`).
        let validUntil: Date?
    }

    /// `query`'s answer: the one held under `key` while no commit since it
    /// was read touched what it read and its time has not come, else Core's;
    /// an answer whose digest is unchanged keeps the held value. `key` leaves
    /// out the moment a query carries; a forced refresh (a boundary, the app
    /// coming back) empties the answers.
    private func held(_ key: String, _ query: WorkspaceQuery) async throws -> WorkspaceQueryResult {
        guard let session else { throw SdkError.closed }
        let held = answers[key]
        if let held, held.validUntil.map({ AppClock.now < $0 }) ?? true,
            try session.readVersion(reads: held.reads) <= held.seq
        {
            return held.value
        }

        let result = try await session.answer { try await $0.scheduleQuery(queries: [query]) }
        guard let value = result.values.first, let hash = result.hashes.first else { throw SdkError.unexpected }
        let shown = held?.hash == hash ? held!.value : value
        answers[key] = Answer(
            value: shown, reads: result.reads, seq: result.seq, hash: hash,
            validUntil: result.validUntil.flatMap(Self.date))
        return shown
    }

    /// Closes a closable alert on this device; Core keeps it closed.
    func dismissAnnouncement(_ id: String) { change(.dismissAnnouncement(id: id)) }

    // MARK: Intents

    // Every status change offers Undo, which commits the opposite change.
    func setHidden(_ item: DeadlineItem, _ hidden: Bool) {
        change(mark(item, hidden: hidden), undoing: UndoAction(
            text: t(hidden ? "app.hidTitle" : "app.shownTitle", ["title": item.title]),
            intent: mark(item, hidden: !hidden)))
    }

    /// For work the LMS never hears of, such as a report handed in on paper.
    func setDone(_ item: DeadlineItem, _ done: Bool) {
        change(mark(item, done: done), undoing: UndoAction(
            text: t(done ? "app.markedDoneTitle" : "app.markedNotDoneTitle", ["title": item.title]),
            intent: mark(item, done: !done)))
    }

    func setPinned(_ item: DeadlineItem, _ pinned: Bool) {
        change(mark(item, pinned: pinned), undoing: UndoAction(
            text: t(pinned ? "app.pinnedTitle" : "app.unpinnedTitle", ["title": item.title]),
            intent: mark(item, pinned: !pinned)))
    }

    private func mark(
        _ item: DeadlineItem, hidden: Bool? = nil, pinned: Bool? = nil, done: Bool? = nil
    ) -> WorkspaceIntent {
        .setAssignmentMark(assignmentId: item.assignmentId, hidden: hidden, pinned: pinned, done: done)
    }

    /// Undo: commits the intent that puts back what the change replaced.
    func applyUndo(_ operation: UndoAction) {
        guard undo == operation else { return }
        undo = nil
        change(operation.intent)
    }

    func dismissUndo(_ operation: UndoAction) {
        if undo == operation { undo = nil }
    }

    /// Retry on `readFailure`.
    func retryRead() {
        readFailure = nil
        Task { await refresh() }
    }

    /// What a control without a form asks for: it goes on when the page that
    /// asked is left, and a failure shows over whichever page is open. The
    /// task tells whether Core took it.
    @discardableResult
    func change(_ intent: WorkspaceIntent, undoing: UndoAction? = nil) -> Task<Bool, Never> {
        Task {
            await notices.attempt {
                try await commit(intent)
                if let undoing { undo = undoing }
            }
        }
    }

    /// What a form saves: it goes on when the form is left, and a failure is
    /// the form's to show.
    func save(_ intent: WorkspaceIntent, undoing: UndoAction? = nil) async throws {
        let saving = Task {
            try await commit(intent)
            if let undoing { undo = undoing }
        }
        try await saving.value
    }

    /// Commits one intent, then re-reads through the same pending read as its
    /// event; after a failure too, since another device may have changed the
    /// row the screen showed.
    private func commit(_ intent: WorkspaceIntent) async throws {
        guard let session else { throw SdkError.closed }
        do {
            _ = try await session.answer { try await $0.commit(intent: intent) }
        } catch {
            await refresh()
            throw error
        }
        await scheduleRefresh()?.value
    }

    /// Pull to refresh and "Refresh now": asks Core's planner for everything;
    /// it orders the sources and reports progress in the sync snapshot.
    func refreshFromSchool() {
        syncHint(.refresh(scope: .everything))
    }

    func checkForUpdate() async {
        guard let session, !checkingUpdate else { return }
        checkingUpdate = true
        defer { checkingUpdate = false }
        _ = try? await session.answer { try await $0.checkAppUpdate() }
    }

    private func apply(_ update: AppUpdate) {
        self.update = update
        updateOffer = update.prompt ? update.release : nil
    }

    /// "Later": Core stops offering `version` until the next launch.
    func closeUpdate(_ version: String) {
        if updateOffer?.version == version { updateOffer = nil }
        try? session?.setAppUpdateAside(version: version)
    }

    func skipUpdate(_ version: String) {
        if updateOffer?.version == version { updateOffer = nil }
        setPreference(.skippedAppVersion(version: version))
    }


    /// Changes settings the screens show (`WorkspaceIntent.setPreferences`);
    /// each names only its own field, so writes need no ordering.
    func setPreferences(_ changes: [Preference]) { change(.setPreferences(changes: changes)) }

    func setPreference(_ change: Preference) { setPreferences([change]) }

    /// Whether this build can read a Matrix card (arm64 devices; not the Intel simulator).
    var canScanMatrix: Bool {
        (try? session?.capabilities().ocr) ?? false
    }

    // MARK: Formatting helpers

    /// The copy to show for an error: an SDK failure's is its code's.
    nonisolated static func describe(_ error: Error) -> String {
        guard let error = error as? SdkError else { return error.localizedDescription }
        return describe(error.failure)
    }

    nonisolated static func describe(_ failure: CoreFailure) -> String {
        t(errorCopyKey(code: failure.code), failure.params)
    }

    nonisolated static func timestamp(_ date: Date, fractional: Bool = false) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.timeZone = .tokyo
        formatter.formatOptions = fractional ? [.withInternetDateTime, .withFractionalSeconds] : [.withInternetDateTime]
        return formatter.string(from: date)
    }

    /// Core writes both `…T10:00:00+09:00` and, for stored runs, `…T01:00:00.123456789+00:00`;
    /// one formatter reads only one of the two.
    nonisolated static func date(_ raw: String) -> Date? {
        if let date = ISO8601DateFormatter().date(from: raw) { return date }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: raw)
    }

    nonisolated static func civil(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }
}

/// A change the feedback capsule offers to undo: what it says, and the intent
/// that puts back what the change replaced.
struct UndoAction: Equatable {
    let id = UUID()
    let text: String
    let intent: WorkspaceIntent

    static func == (a: UndoAction, b: UndoAction) -> Bool { a.id == b.id }
}

extension TimeZone {
    static let tokyo = TimeZone(identifier: "Asia/Tokyo") ?? .current
}

extension Calendar {
    /// School dates are Tokyo dates wherever the phone is.
    static let tokyo: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .tokyo
        calendar.locale = Locale(identifier: "ja_JP")
        calendar.firstWeekday = 2
        return calendar
    }()
}


// MARK: - Reset

/// Settings → Reset over Core's `reset`: Core decides what each scope
/// removes, stops iCloud sync before a full reset and announces the change,
/// which re-reads every screen.
extension AppModel {
    func resetPreview(_ request: ResetRequest) async throws -> ResetSummary {
        guard let session else { throw SdkError.closed }
        return try await session.answer { try await $0.resetPreview(request: request) }
    }

    func reset(_ request: ResetRequest) async throws {
        guard let session else { return }
        do {
            defer {
                timetableWeeks.invalidate(discard: true)
                lastTimetableAxis = nil
            }
            _ = try await session.reset(request: request)
        }
        await refreshAccounts()
        await refreshSyncSnapshot()
        await backup.refresh()
    }
}

// MARK: - Timetable: a class's room

extension AppModel {
    /// The form for a class's room (Core's `ClassRoom`), where
    /// `Occurrence.roomEditable` offers it.
    func classRoom(_ key: String) async throws -> ClassRoom {
        guard case let .classRoom(form) = try await ask(.classRoom(key: key)) else { throw SdkError.unexpected }
        return form
    }

    /// Sets it for the classes `scope` names.
    func setClassRoom(_ key: String, room: String, scope: RoomScope) async throws {
        try await save(.setClassRoom(key: key, room: room, scope: scope, seen: nil))
    }
}

// MARK: - Timetable session marks and upcoming exams

extension AppModel {
    /// Opening an item of 今日's 新着: Core stops listing it until it changes.
    func markRecentSeen(_ list: RecentKind, _ id: String) { change(.markRecentSeen(list: list, id: id)) }

    /// 新着's read all: Core stops listing everything new now, past the few it
    /// shows too.
    func markAllRecentSeen() { change(.markAllRecentSeen) }

    /// Marks one session (`Occurrence.key`); `.class` is a plain class, and
    /// Core clears the mark when that is the default.
    /// The commit names `calendar`, which re-queries the week.
    func markSession(_ key: String, _ mark: SessionMark) async {
        // Marks commit one at a time, in the order they were tapped.
        let previous = pendingSessionMark
        let markTask = Task {
            await previous?.value
            // Undo puts back the record exactly as Core found it.
            await change(
                .markSession(key: key, mark: mark),
                undoing: UndoAction(text: t(Self.sessionMarkedText(mark)), intent: .undoMarkSession(key: key))
            ).value
        }
        pendingSessionMark = markTask
        await markTask.value
    }

    private static func sessionMarkedText(_ mark: SessionMark) -> String {
        switch mark {
        case .exam: "app.markedExam"
        case .quiz: "app.markedQuiz"
        case .cancelled: "app.markedCancelled"
        case .class: "app.markedClass"
        }
    }
}

// MARK: Course page: which lesson each class is

extension AppModel {
    /// What a search inside the course finds (Core's `CourseSearch`). Asked
    /// fresh each time: an answer held under the course alone would be
    /// another query's.
    func courseSearch(_ id: String, query: String) async throws -> CourseSearch {
        guard case let .courseSearch(found) = try await ask(.courseSearch(courseId: id, query: query))
        else { throw SdkError.unexpected }
        guard let found else { throw Self.courseGone }
        return found
    }
}

// MARK: Timetable: weekly events

extension AppModel {
    /// What a new weekly event starts as (Core's `NewEventDraft`): the
    /// weekday and quarter of `day`, at `periods` when a cell chose them,
    /// else 5–6限.
    func newEventDraft(on day: Date, periods: Data? = nil) async throws -> NewEventDraft {
        let query = WorkspaceQuery.newEventDraft(date: Self.civil(day), weekday: nil, periods: periods)
        guard case let .newEventDraft(draft) = try await ask(query) else { throw SdkError.unexpected }
        return draft
    }

    /// Whether a weekly event's form can be saved, as saving judges it
    /// (Core's `EventCheck`).
    func eventCheck(title: String, days: [UInt8], startTime: String, endTime: String) async throws -> EventCheck {
        let query = WorkspaceQuery.eventCheck(
            title: title, days: Data(days), startTime: startTime, endTime: endTime, color: nil)
        guard case let .eventCheck(check) = try await ask(query) else { throw SdkError.unexpected }
        return check
    }

    /// A stored weekly event as its form opens on it (Core's `EventDraft`).
    func eventDraft(id: String) async throws -> EventDraft {
        guard case let .eventDraft(draft) = try await ask(.eventDraft(id: id)) else { throw SdkError.unexpected }
        return draft
    }

    /// Saves a weekly event to `termId` (`WorkspaceIntent.saveEvent`), as the
    /// desktop's event editor does: a new one, to which Core gives a colour,
    /// or with `editing` the stored one its form opened on, keeping `color`.
    func saveEvent(
        termId: String, title: String, room: String, days: [UInt8], startTime: String, endTime: String,
        color: String?, editing: EditedRow?
    ) async throws {
        let draft = EventFields(
            title: title, days: Data(days), startTime: startTime, endTime: endTime, room: room, color: color)
        try await save(.saveEvent(draft: draft, termId: termId, editing: editing))
    }

    /// Deletes the stored weekly event its form opened on.
    func deleteEvent(_ editing: EditedRow) async throws {
        try await save(.deleteEvent(event: editing))
    }
}

// MARK: Settings pages (学習プロフィール, データ更新)

extension AppModel {
    /// The study profile as the workspace stores it (`academicProfile`).
    struct StudyProfile: Equatable {
        var admissionYear: Int32?
        var enrollments: [StudyEnrollment]
    }

    func studyProfile() async throws -> StudyProfile {
        guard case let .studyProfile(view) = try await held("studyProfile", .studyProfile) else { throw SdkError.unexpected }
        return StudyProfile(admissionYear: view.admissionYear, enrollments: view.studyEnrollments)
    }

    /// Saves the cohort and degree history through the desktop's intent.
    func setStudyProfile(_ profile: StudyProfile) async throws {
        try await save(.setStudyProfile(admissionYear: profile.admissionYear, studyEnrollments: profile.enrollments))
    }

    func departments() async throws -> [DepartmentView] {
        guard case let .departments(departments) = try await held("departments", .departments) else { throw SdkError.unexpected }
        return departments
    }
}
