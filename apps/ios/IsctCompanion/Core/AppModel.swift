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
    /// The class changes that wait for the person, by date.
    private(set) var sessionReviews: [SessionReview] = []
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
    /// One "needs you" banner (sync feedback level 3).
    private(set) var problem: String?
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

    /// One of Core's sync sources (`lms`, `kyomu`, `references`, `catalog`).
    func syncSource(_ source: String) -> SourceView? {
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
                config: config, vault: KeychainVault(), browser: browser, cloud: cloud,
                webCookies: WebCookieSeed(),
                webAuth: BrowserAuthentication(),
                iosGoogleClientId: Bundle.main.object(forInfoDictionaryKey: "IsctGoogleClientID") as? String,
                browserOpener: nil, driveTokens: nil)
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
            if let directive = try? session.wakeDirective() { apply(directive) }
            if foreground && !inFront { _ = try? session.resume() }
            if !foreground && inFront { _ = try? session.suspend() }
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
        guard let session,
              case .widgetRoute(let route) = try await session.widgetRoute(url: url.absoluteString).value()
        else { return nil }
        return route
    }

    func scenePhase(_ phase: ScenePhase) {
        guard let session else { return }
        switch phase {
        case .active:
            _ = try? session.resume()
            syncHint(.foreground)
            armDeadline()
            scheduleRefresh(force: true)
        case .background:
            deadlineTask?.cancel()
            deadlineTask = nil
            syncHint(.background)
            _ = try? session.suspend()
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
        await opportunity(budget: 25, network: true)
    }

    /// One processing task: Core's local work only. iOS's expiration ends it.
    func backgroundMaintenance(_ task: BGProcessingTask) {
        Task {
            let id = UUID().uuidString
            task.expirationHandler = { [weak self] in
                Task { @MainActor in _ = try? self?.session?.endBackgroundOpportunity(id: id) }
            }
            await opportunity(budget: 60, network: false, id: id)
            task.setTaskCompleted(success: true)
        }
    }

    private func opportunity(budget: UInt32, network: Bool, id: String = UUID().uuidString) async {
        await start()
        guard let session,
            let operation = try? session.beginBackgroundOpportunity(id: id, budgetSeconds: budget, network: network)
        else { return }
        await withTaskCancellationHandler {
            _ = try? await operation.awaitResult()
        } onCancel: {
            _ = try? operation.cancel()
        }
        await refresh()
        if let directive = try? session.wakeDirective() { apply(directive) }
        scheduleBackgroundWork()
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
                case let .event(event):
                    switch event.name {
                    case "sync-snapshot":
                        if let snapshot = try? decodeSyncSnapshot(payload: event.payload) {
                            apply(snapshot)
                        }
                    case "school-session":
                        if let snapshot = try? decodeSchoolSession(payload: event.payload) {
                            apply(snapshot)
                            await refreshCredentials()
                        } else {
                            await refreshAccounts()
                        }
                    case "ocr-progress":
                        if let row = try? JSONSerialization.jsonObject(with: Data(event.payload.utf8)) as? [String: Any],
                            let operation = (row["operationId"] as? NSNumber)?.uint64Value,
                            operation == ocrOperation,
                            let completed = (row["completed"] as? NSNumber)?.intValue
                        {
                            ocrProgress = completed
                        }
                    case "cloud-sync-state":
                        await backup.refresh()
                    case "wake-directive":
                        if let next = try? decodeWakeDirective(payload: event.payload) { apply(next) }
                    case "exam-account":
                        if let account = try? decodeExamAccount(payload: event.payload) { examAccount = account }
                    case "app-update":
                        if let update = try? decodeAppUpdate(payload: event.payload) { apply(update) }
                    case "school-web-page", "school-web-notice":
                        web.receive(event.name, payload: event.payload)
                    // No screen here lists finder results; the catalog
                    // changes once per department while it downloads.
                    case "school-download", "catalog-changed":
                        break
                    case "workspace-changed":
                        scheduleRefresh()
                    default:
                        break
                    }
                case .snapshotRequired:
                    try? session?.refreshWidgets()
                    scheduleRefresh(force: true)
                    if let next = try? session?.wakeDirective() { apply(next) }
                    if let update = try? session?.appUpdate() { apply(update) }
                    web.refreshPages()
                    await refreshAccounts()
                    await refreshSyncSnapshot()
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
        }, failed: { self.problem = Self.describe($0) })
    }

    func refresh() async { await scheduleRefresh(force: true)?.value }

    private func readDashboard(_ session: Session, generation: Int) async throws {
        let date = AppClock.now
        let now = Self.timestamp(date, fractional: true)
        guard case var .schedule(result) = try await session.scheduleQuery(queries: [
                .preferences, .today(now: now),
                .assignmentBoard(now: now, term: nil), .teachingPeriods, .announcements,
                .sessionReviews,
              ]).value() else { throw SdkError(.unavailable, "dashboard") }

        // A new install may have no term for an overview yet.
        var newOverview: WorkspaceOverview?
        if case let .schedule(overview)? = try? await session.scheduleQuery(queries: [.workspaceOverview(term: "")]).value(),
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
            case let .sessionReviews(list): sessionReviews = list
            default: break
            }
        }
        dashboardHashes = Array(result.hashes.prefix(result.values.count))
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
        if case let .schoolSession(snapshot)? = try? await session.schoolSession().value() {
            apply(snapshot)
        }
        await refreshCredentials()
    }

    private func refreshCredentials() async {
        guard let session else { return }
        if case let .credentials(status)? = try? await session.credentialStatus().value() {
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
        if case let .sync(snapshot)? = try? await session.syncSnapshot().value() {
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

    func week(starting monday: Date) async -> TimetablePage? {
        guard let session else { return nil }
        return await timetableWeeks.week(starting: monday, session: session)
    }

    /// A quarter as an iCalendar file, written by Core as the desktop's export.
    func quarterIcs(term: String, scope: CalendarExportScope) async throws -> String {
        guard let session else { throw SdkError(.unavailable, "quarter calendar") }
        let query = WorkspaceQuery.quarterIcs(term: term, scope: scope, generatedAt: Self.timestamp(AppClock.now))
        guard case let .schedule(result) = try await session.scheduleQuery(queries: [query]).value(),
            case let .quarterIcs(text)? = result.values.first
        else { throw SdkError(.unavailable, "quarter calendar") }
        return text
    }

    /// The quarter's courses as Core lists them for the course list.
    func lectureList(_ term: String) async -> LectureList? {
        guard case let .lectureList(view)? = await answer(
            .lectureList(term: term, now: Self.timestamp(AppClock.now)), key: "lectureList/\(term)")
        else { return nil }
        return view
    }

    func examShare(_ action: ExamAction) async throws -> ExamAnswer {
        guard let session,
            case let .examShare(answer) = try await session.examShare(action: action).value()
        else { throw SdkError(.unavailable, "unavailable") }
        if case let .account(account) = answer { examAccount = account }
        return answer
    }

    func examCourses() async -> ExamCourseList? {
        guard case let .examCourses(list)? = await answer(.examCourses, key: "examCourses")
        else { return nil }
        return list
    }

    /// One quarter's assignments as Core groups them, for 授業's 課題.
    func board(term: String) async -> AssignmentBoard? {
        guard case let .assignmentBoard(board)? = await answer(
            .assignmentBoard(now: Self.timestamp(AppClock.now), term: term), key: "board/\(term)")
        else { return nil }
        return board
    }

    /// The last axis Core gave, so a timetable draws its rows at once.
    var lastTimetableAxis: TimetableAxis?

    /// A course's LMS content lesson by lesson.
    func courseContent(_ id: String) async -> CourseContent? {
        guard case let .courseContent(content)? = await answer(
            .courseContent(courseId: id, now: Self.timestamp(AppClock.now)), key: "courseContent/\(id)")
        else { return nil }
        return content
    }

    /// One assignment with its LMS text and files, for the in-app page.
    func assignmentDetail(_ id: String) async -> AssignmentDetail? {
        guard case let .assignmentDetail(detail)? = await answer(
            .assignmentDetail(assignmentId: id), key: "assignmentDetail/\(id)")
        else { return nil }
        return detail
    }

    /// The class-days editor's preview: the course's class days as `draft`
    /// would leave them, numbered, without writing (Core's `ClassDays`).
    /// With `edit`, Core makes that change first and the view carries the
    /// next draft.
    func classDays(_ courseId: String, draft: ClassDayDraft, edit: ClassDayEdit? = nil) async -> ClassDaysView? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [
                .classDays(courseId: courseId, now: Self.timestamp(AppClock.now), draft: draft, edit: edit)
            ]).value(),
            case let .classDays(view)? = result.values.first
        else { return nil }
        return view
    }

    func deadlineDisplay(at: String) async -> TaskDeadlineView? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [
                .deadlineDisplay(at: at, now: Self.timestamp(AppClock.now, fractional: true))
            ]).value(),
            case let .deadlineDisplay(display)? = result.values.first
        else { return nil }
        return display
    }

    /// The academic year (April–March) a date belongs to.
    func academicYear(of date: Date) async -> Int32? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [
                .academicYears(date: Self.civil(date), selectedYear: 0)
            ]).value(),
            case let .academicYears(index)? = result.values.first
        else { return nil }
        return index.currentYear
    }

    /// Every week of an academic year with its quarter, for the timetable picker.
    func timetableYear(_ year: Int32) async -> TimetableYear? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [.timetableYear(year: year)]).value(),
            case let .timetableYear(view)? = result.values.first
        else { return nil }
        return view
    }

    /// What an item or link of the course `courseId` opens as; a file is
    /// downloaded (or reused) through the signed-in LMS session.
    func openMaterial(courseId: String, source: String) async -> IsctCore.Material? {
        guard let session,
            case let .material(material)? = try? await session.openMaterial(
                courseId: courseId, source: source, download: true, readText: false, limit: nil
            ).value()
        else { return nil }
        return material
    }

    /// A picture in the course's text, from the course folder or downloaded
    /// within Core's automatic download limit.
    func loadPicture(courseId: String, source: String) async -> IsctCore.Material? {
        guard let session,
            case let .material(material)? = try? await session.loadPicture(courseId: courseId, source: source).value()
        else { return nil }
        return material
    }

    /// A course's page as of now: exams already over are left out.
    func courseDetail(_ id: String) async -> CourseDetail? {
        guard case let .courseDetail(detail)? = await answer(
            .courseDetail(courseId: id, now: Self.timestamp(AppClock.now)), key: "courseDetail/\(id)")
        else { return nil }
        return detail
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
    private func answer(_ query: WorkspaceQuery, key: String) async -> WorkspaceQueryResult? {
        guard let session else { return nil }
        let held = answers[key]
        if let held, held.validUntil.map({ AppClock.now < $0 }) ?? true,
            let version = try? session.readVersion(reads: held.reads), version <= held.seq
        {
            return held.value
        }
        guard case let .schedule(result)? = try? await session.scheduleQuery(queries: [query]).value(),
            let value = result.values.first, let hash = result.hashes.first
        else { return nil }
        let shown = held?.hash == hash ? held!.value : value
        answers[key] = Answer(
            value: shown, reads: result.reads, seq: result.seq, hash: hash,
            validUntil: result.validUntil.flatMap(Self.date))
        return shown
    }


    /// Closes a closable alert on this device; Core keeps it closed.
    func dismissAnnouncement(_ id: String) async {
        await editWorkspace(.dismissAnnouncement(id: id))
    }

    // MARK: Intents

    // Every status change offers Undo, which commits the opposite change.
    func setHidden(_ item: DeadlineItem, _ hidden: Bool) async {
        if await mark(item.assignmentId, hidden: hidden, pinned: nil) {
            undo = UndoAction(
                text: t(hidden ? "app.hidTitle" : "app.shownTitle", ["title": item.title]),
                intent: .setAssignmentMark(assignmentId: item.assignmentId, hidden: !hidden, pinned: nil, done: nil))
        }
    }

    /// For work the LMS never hears of, such as a report handed in on paper.
    func setDone(_ item: DeadlineItem, _ done: Bool) async {
        if await mark(item.assignmentId, hidden: nil, pinned: nil, done: done) {
            undo = UndoAction(
                text: t(done ? "app.markedDoneTitle" : "app.markedNotDoneTitle", ["title": item.title]),
                intent: .setAssignmentMark(assignmentId: item.assignmentId, hidden: nil, pinned: nil, done: !done))
        }
    }

    func setPinned(_ item: DeadlineItem, _ pinned: Bool) async {
        if await mark(item.assignmentId, hidden: nil, pinned: pinned) {
            undo = UndoAction(
                text: t(pinned ? "app.pinnedTitle" : "app.unpinnedTitle", ["title": item.title]),
                intent: .setAssignmentMark(assignmentId: item.assignmentId, hidden: nil, pinned: !pinned, done: nil))
        }
    }

    /// Undo: commits the intent that puts back what the change replaced.
    func applyUndo(_ operation: UndoAction) async {
        guard undo == operation else { return }
        undo = nil
        _ = await editWorkspace(operation.intent)
    }

    func dismissUndo(_ operation: UndoAction) {
        if undo == operation { undo = nil }
    }
    func dismissProblem() { problem = nil }

    /// Route a committed intent through the same pending read as its event.
    private func commit(_ intent: WorkspaceIntent) async throws {
        guard let session else { throw SdkError.closed }
        do {
            guard case .committed = try await session.commit(intent: intent).value()
            else { throw SdkError(.unavailable, "workspace commit") }
            await scheduleRefresh()?.value
        } catch let error as SdkError where error.code == .conflict {
            await refresh()
            throw error
        }
    }

    @discardableResult
    private func editWorkspace(_ intent: WorkspaceIntent) async -> Bool {
        do { try await commit(intent); return true }
        catch let error as SdkError where error.code == .conflict { return false }
        catch { problem = Self.describe(error); return false }
    }

    @discardableResult
    private func mark(_ id: String, hidden: Bool?, pinned: Bool?, done: Bool? = nil) async -> Bool {
        await editWorkspace(.setAssignmentMark(assignmentId: id, hidden: hidden, pinned: pinned, done: done))
    }

    /// Pull to refresh and "Refresh now": asks Core's planner for everything;
    /// it orders the sources and reports progress in the sync snapshot.
    func refreshFromSchool() {
        problem = nil
        syncHint(.refresh(scope: .everything))
    }

    func checkForUpdate() async {
        guard let session, !checkingUpdate else { return }
        checkingUpdate = true
        defer { checkingUpdate = false }
        _ = try? await session.checkAppUpdate().value()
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

    func skipUpdate(_ version: String) async {
        if updateOffer?.version == version { updateOffer = nil }
        await setPreference(.skippedAppVersion(version: version))
    }


    /// Changes settings the screens show (`WorkspaceIntent.setPreferences`);
    /// each names only its own field, so writes need no ordering.
    func setPreferences(_ changes: [Preference]) async {
        await editWorkspace(.setPreferences(changes: changes))
    }

    func setPreference(_ change: Preference) async {
        await setPreferences([change])
    }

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
    func resetPreview(_ request: ResetRequest) async -> ResetSummary? {
        guard let session else { return nil }
        return try? await session.resetPreview(request: request)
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
        problem = nil
        await refreshAccounts()
        await refreshSyncSnapshot()
        await backup.refresh()
    }
}

// MARK: - Timetable: a class's room, an exam's form

extension AppModel {
    /// The form for a class's room (Core's `ClassRoom`), where
    /// `Occurrence.roomEditable` offers it.
    func classRoom(_ key: String) async -> ClassRoom? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [.classRoom(key: key)]).value(),
            case let .classRoom(form)? = result.values.first
        else { return nil }
        return form
    }

    /// Sets it for the classes `scope` names; `seen` is the form's own.
    /// `false` when Core did not take it.
    func setClassRoom(_ key: String, room: String, scope: RoomScope, seen: String) async -> Bool {
        await editWorkspace(.setClassRoom(key: key, room: room, scope: scope, seen: seen))
    }

    /// The exam or quiz a block draws, with its published facts, for its form.
    func exam(_ block: Occurrence) async -> ExamView? {
        guard let session, let term = block.termId,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [
                .lectureList(term: term, now: Self.timestamp(AppClock.now))
            ]).value(),
            case let .lectureList(list)? = result.values.first
        else { return nil }
        return list.exams.first { $0.key == block.key }
    }

    /// Sets an exam's own date, times and room; nothing given follows the
    /// published exam. `false` when Core did not take it.
    func editExam(_ key: String, date: String?, startTime: String?, endTime: String?, room: String?) async -> Bool {
        await editWorkspace(.editExam(
            examKey: key, date: date, startTime: startTime, endTime: endTime, room: room, ifChanged: false))
    }

    /// Settles a change that waits. `false` when it changed since `review`
    /// was read; `sessionReviews` then holds it as it is now.
    func decideSession(_ review: SessionReview, _ decision: SessionDecision) async throws -> Bool {
        do {
            try await commit(.decideSession(review: review.id, version: review.version, decision: decision))
            return true
        } catch let error as SdkError where error.code == .conflict {
            return false
        }
    }
}

// MARK: - Timetable session marks and upcoming exams

extension AppModel {
    /// Opening an item of 今日's 新着: Core stops listing it until it changes.
    func markRecentSeen(_ list: RecentKind, _ id: String) async {
        await markSeen(.markRecentSeen(list: list, id: id))
    }

    /// 新着's read all: Core stops listing everything new now, past the few it
    /// shows too.
    func markAllRecentSeen() async {
        await markSeen(.markAllRecentSeen)
    }

    private func markSeen(_ intent: WorkspaceIntent) async {
        try? await commit(intent)
    }

    /// Marks one session (`Occurrence.key`) as `exam`, `quiz`, `cancelled` or
    /// `class` (a plain class; Core clears the mark when that is the default).
    /// The commit names `calendar`, which re-queries the week.
    func markSession(_ key: String, _ mark: String) async {
        // Marks commit one at a time, in the order they were tapped.
        let previous = pendingSessionMark
        let markTask = Task {
            await previous?.value
            // Undo puts back the record exactly as Core found it.
            if await editWorkspace(.markSession(key: key, mark: mark)) {
                undo = UndoAction(text: t(Self.sessionMarkedText(mark)), intent: .undoMarkSession(key: key))
            }
        }
        pendingSessionMark = markTask
        await markTask.value
    }

    private static func sessionMarkedText(_ mark: String) -> String {
        switch mark {
        case "exam": "app.markedExam"
        case "quiz": "app.markedQuiz"
        case "cancelled": "app.markedCancelled"
        default: "app.markedClass"
        }
    }
}

// MARK: Course page: which lesson each class is

extension AppModel {
    /// Commits a change to which lesson a course's classes are
    /// (`recordLesson`, `removeLessonMark`, `setLessonMarks`) and offers Undo
    /// with `text`, which commits `undo`. `false` when Core did not take it.
    func editLessons(_ intent: WorkspaceIntent, text: String, undo: WorkspaceIntent) async -> Bool {
        guard await editWorkspace(intent) else { return false }
        self.undo = UndoAction(text: text, intent: undo)
        return true
    }

    /// What a search inside the course finds (Core's `CourseSearch`). Asked
    /// fresh each time: an answer held under the course alone would be
    /// another query's.
    func courseSearch(_ id: String, query: String) async -> CourseSearch? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(
                queries: [.courseSearch(courseId: id, query: query)]).value(),
            case let .courseSearch(found)? = result.values.first
        else { return nil }
        return found
    }
}

// MARK: Timetable: weekly events

extension AppModel {
    /// What a new weekly event starts as (Core's `NewEventDraft`): the
    /// weekday and quarter of `day`, at `periods` when a cell chose them,
    /// else 5–6限.
    func newEventDraft(on day: Date, periods: Data? = nil) async -> NewEventDraft? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(
                queries: [.newEventDraft(date: Self.civil(day), weekday: nil, periods: periods)]).value(),
            case let .newEventDraft(draft)? = result.values.first
        else { return nil }
        return draft
    }

    /// Whether a weekly event's form can be saved, as saving judges it
    /// (Core's `EventCheck`).
    func eventCheck(title: String, days: [UInt8], startTime: String, endTime: String) async -> EventCheck? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [
                .eventCheck(title: title, days: Data(days), startTime: startTime, endTime: endTime, color: nil)
            ]).value(),
            case let .eventCheck(check)? = result.values.first
        else { return nil }
        return check
    }

    /// A stored weekly event as its form opens on it (Core's `EventDraft`);
    /// none once it is gone.
    func eventDraft(id: String) async -> EventDraft? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [.eventDraft(id: id)]).value(),
            case let .eventDraft(draft)? = result.values.first
        else { return nil }
        return draft
    }

    /// Saves a weekly event to `termId` (`WorkspaceIntent.saveEvent`), as the
    /// desktop's event editor does: a new one, to which Core gives a colour,
    /// or with `editing` the stored one its form opened on, keeping `color`.
    /// `false` when Core did not take it.
    func saveEvent(
        termId: String, title: String, room: String, days: [UInt8], startTime: String, endTime: String,
        color: String?, editing: EditedRow?
    ) async -> Bool {
        var draft: [String: Any] = [
            "title": title, "room": room, "days": days.map(Int.init), "startTime": startTime, "endTime": endTime,
        ]
        if let color { draft["color"] = color }
        guard let data = try? JSONSerialization.data(withJSONObject: draft),
            let json = String(data: data, encoding: .utf8)
        else { return false }
        return await editWorkspace(.saveEvent(draft: json, termId: termId, editing: editing))
    }

    /// Deletes the stored weekly event its form opened on.
    func deleteEvent(_ editing: EditedRow) async -> Bool {
        await editWorkspace(.deleteEvent(event: editing))
    }
}

// MARK: Settings pages (学習プロフィール, データ更新)

extension AppModel {
    /// The study profile as the workspace stores it (`academicProfile`).
    struct StudyProfile: Equatable {
        var admissionYear: Int32?
        var enrollments: [StudyEnrollment]
    }

    func studyProfile() async -> StudyProfile? {
        guard case let .studyProfile(view)? = await answer(.studyProfile, key: "studyProfile")
        else { return nil }
        return StudyProfile(admissionYear: view.admissionYear, enrollments: view.studyEnrollments)
    }

    /// Saves the cohort and degree history through the desktop's intent.
    func setStudyProfile(_ profile: StudyProfile) async throws {
        try await commit(.setStudyProfile(admissionYear: profile.admissionYear, studyEnrollments: profile.enrollments))
    }

    /// The syllabus departments, as the desktop's course finder lists them.
    func departments() async -> [FinderDepartment] {
        guard let session, let term = today?.term, let year = UInt16(term.prefix(4)),
            case let .finder(page)? = try? await session.finderQuery(request: FinderRequest(
                year: year, term: term, includeIneligible: false, keys: [], input: "", action: nil,
                offset: 0, limit: 0
            )).value()
        else { return [] }
        return page.context.departments
    }
}
