import BackgroundTasks
import IsctCore
import QuickLook
import SwiftUI

@main
struct IsctCompanionApp: App {
    @State private var model = AppModel()
    @State private var inbox = InboxModel()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        Guide.configure()
        NotificationScheduler.presentInForeground()
        // Registered before launch ends, as iOS requires; SwiftUI's
        // `.backgroundTask` covers app refresh only.
        BGTaskScheduler.shared.register(forTaskWithIdentifier: AppModel.backgroundMaintenance, using: .main) {
            task in
            guard let task = task as? BGProcessingTask else { return }
            MainActor.assumeIsolated {
                guard let model = AppModel.shared else {
                    task.setTaskCompleted(success: false)
                    return
                }
                model.backgroundMaintenance(task)
            }
        }
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .environment(model.web)
                .environment(inbox)
                .task { await model.start() }
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.significantTimeChangeNotification)) { _ in
                    model.refreshWidgets()
                }
        }
        .onChange(of: scenePhase) { _, phase in model.scenePhase(phase) }
        .backgroundTask(.appRefresh(AppModel.backgroundRefresh)) { [model] in
            await model.backgroundRefresh()
        }
    }
}

/// The desktop's pages (`routes.ts`), as tabs, rail rows or both.
enum AppTab: Hashable, CaseIterable {
    case today, timetable, lectures, web, courseInfo, settings

    var title: String {
        switch self {
        case .today: t("common.today")
        case .timetable: t("common.timetable")
        case .lectures: t("common.courses")
        case .web: t("common.web")
        case .courseInfo: t("courseInfo.title")
        case .settings: t("common.settings")
        }
    }

    var symbol: String {
        switch self {
        case .today: "calendar"
        case .timetable: "square.grid.3x3"
        case .lectures: "books.vertical"
        case .web: "globe"
        case .courseInfo: "doc.on.doc"
        case .settings: "gearshape"
        }
    }
}

/// Which container the pages sit in (slotledger `approach/ipad-landscape-workstation`).
/// The window's size picks it, on iPhone and iPad alike: the tab bar when
/// stacked, the desktop's workstation otherwise.
enum Layout {
    /// The desktop rule (`form-factor.ts`): one column up to 600 pt wide or in
    /// portrait up to 1100 pt, the workstation otherwise.
    static func isStacked(_ size: CGSize) -> Bool {
        size.width <= 600 || (size.height > size.width && size.width <= 1100)
    }

    /// iPhone and iPad differ on purpose: the iPad adds 授業. This is the one
    /// runtime device check AGENTS.md allows (one iOS binary, two idioms).
    /// Assignments live on 今日, and 設定 is the last tab.
    static var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    /// The pages the TabView holds, whatever the window's size: a page left
    /// out loses everything open and typed in it.
    static let pages: [AppTab] = isPad
        ? [.today, .timetable, .lectures, .web, .courseInfo, .settings]
        : [.today, .timetable, .web, .courseInfo, .settings]

    /// The pages the window offers. In a narrow Split View the tab bar sits at
    /// the bottom, where a sixth item would fold into "More": there it is the
    /// iPhone's.
    static func tabs(width: CGFloat) -> [AppTab] {
        width > 600 ? pages : pages.filter { $0 != .lectures }
    }

    /// The workstation's rail, as desktop's; 設定 sits apart at its foot.
    static let rail: [AppTab] = [.today, .timetable, .lectures, .web, .courseInfo]
}

/// 授業's two lists, as desktop's LectureDesk switches them.
enum LectureMode: Hashable {
    case courses, assignments
}

/// A course pushed from any row, block or card. `zoom` names the view it
/// grows out of, when there is one.
struct CourseRoute: Hashable {
    let id: String
    var zoom: String? = nil

    /// One course, whichever row it grew out of.
    static func == (left: CourseRoute, right: CourseRoute) -> Bool { left.id == right.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// Every assignment of the quarter, pushed from 課題.
struct AssignmentRecordRoute: Hashable {}
struct AssignmentListRoute: Hashable {}

/// The one owner of what each page has pushed. Every push goes through a
/// page's path: a view pushed outside it (a destination-closure
/// NavigationLink) is dropped the moment a value is appended, which popped
/// the screen the person was on.
///
/// 今日 and 授業 open beside their list on the workstation and over it when
/// stacked. Both are the same path in the same stack (`SplitPage`), so
/// turning the screen keeps what is open and typed there.
@MainActor
@Observable
final class Navigator {
    var tab: AppTab = .today
    var paths: [AppTab: NavigationPath] = [:]
    /// The first page of each path, which `NavigationPath` does not tell.
    private var firsts: [AppTab: any Hashable] = [:]
    /// The quarter 授業 shows, this quarter until one is picked.
    private(set) var lectureTerm: String?
    /// Whether 授業 lists the quarter's courses or its assignments.
    private(set) var lectureMode = LectureMode.courses
    /// What the workstation's 授業 had open beside the list not shown.
    private var lectureAside: (any Hashable)?
    var timetableDate: String?
    /// The workstation is up: 今日 and 授業 open beside their list.
    var workbench = false

    /// The first page `tab` has open, while it has any.
    func first(in tab: AppTab) -> (any Hashable)? {
        paths[tab]?.isEmpty == false ? firsts[tab] : nil
    }

    /// Pushes onto the current page, for actions that cannot be a
    /// NavigationLink (menu items, buttons).
    func push(_ route: any Hashable) {
        var path = paths[tab] ?? NavigationPath()
        path.append(route)
        paths[tab] = path
    }

    /// A page came up in `tab`'s stack, by whichever way it was pushed.
    func appeared(_ route: any Hashable, in tab: AppTab) {
        if paths[tab]?.count == 1 { firsts[tab] = route }
    }

    /// Opens from 今日's column: beside it on the workstation, pushed
    /// otherwise. Opening what is already open closes it, as on desktop.
    func open(_ route: any Hashable) {
        guard workbench, tab == .today else { return push(route) }
        let shown = first(in: .today).map { AnyHashable($0) == AnyHashable(route) } ?? false
        show(shown && paths[.today]?.count == 1 ? nil : route, in: .today)
    }

    /// Makes `route` all that `tab` has open, or closes what it has.
    func show(_ route: (any Hashable)?, in tab: AppTab) {
        var path = NavigationPath()
        if let route { path.append(route) }
        firsts[tab] = route
        // A page takes the place of the one before it; it does not slide over.
        var transaction = Transaction()
        transaction.disablesAnimations = route != nil && paths[tab]?.isEmpty == false
        withTransaction(transaction) { paths[tab] = path }
    }

    /// Back to the page's root: its list, with 授業's choice still open beside it.
    func returnToRoot(_ tab: AppTab) {
        if workbench, tab == .lectures, let count = paths[tab]?.count, count > 0 {
            paths[tab]?.removeLast(count - 1)
        } else {
            paths[tab] = NavigationPath()
        }
    }

    /// Switches 授業's list. On the workstation each list has its own page open.
    func showLectures(_ mode: LectureMode) {
        guard mode != lectureMode else { return }
        lectureMode = mode
        guard workbench else {
            // One column has nothing beside it: kept, it would come back beside
            // the other list.
            lectureAside = nil
            return
        }
        let left = first(in: .lectures)
        show(lectureAside, in: .lectures)
        lectureAside = left
    }

    func showLectures(of term: String) {
        lectureTerm = term
        lectureAside = nil
        show(nil, in: .lectures)
    }
}

/// How a view opens a route. Pages push; 今日's column opens beside itself
/// on the workstation (`Navigator.open`).
struct PushAction {
    var action: (any Hashable) -> Void = { _ in }

    func callAsFunction(_ route: some Hashable) { action(route) }
}

extension EnvironmentValues {
    @Entry var push = PushAction()
    /// The tab whose stack a page is in.
    @Entry var stackTab = AppTab.today
}

struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(WebRouter.self) private var web
    @Environment(InboxModel.self) private var inbox
    @Environment(\.scenePhase) private var scenePhase
    @State private var navigator = Navigator()
    @State private var sitePress = SitePickerPress()
    @State private var calendarFile: QuarterCalendarFile?
    /// A quarter's .ics is being written; another pick waits for it.
    @State private var exportingCalendar = false
    @State private var campusMapRequest: CampusMapRequest?
    @State private var widgetURL: URL?
    /// The shown page's bottom safe area, which the tab bar is part of.
    @State private var pageBottom: CGFloat = 0
    @Environment(\.openURL) private var openURL
    @Namespace private var zoom

    var body: some View {
        content
            .environment(\.openCampusMap) { campusMapRequest = CampusMapRequest(room: $0) }
            .environment(\.exportCalendar, CalendarExportAction { export(term: $0, $1) })
            // Keep the cover independent of list rows and the current window layout.
            .fullScreenCover(item: $campusMapRequest, onDismiss: model.campusMapClose) { request in
                CampusMapScreen(request: request)
            }
            .modifier(CampusPrintPresentation())
            // System controls follow the app's language.
            .environment(\.locale, Localizer.shared.locale)
            .environment(\.isctTheme, model.preferences?.theme ?? "warm")
            .onOpenURL { url in
                if url.isFileURL {
                    Task { await inbox.receiveOpenIn(url) }
                } else if url.host == "inbox" {
                    inbox.refresh()
                } else if url.host == "print" {
                    NotificationCenter.default.post(name: CampusPrintRequest.handedOver, object: nil)
                } else if url.host == "widget" {
                    widgetURL = url
                }
            }
            .quickLookPreview(Binding(get: { web.downloads.first }, set: { value in
                if value == nil { web.dismissDownload() }
            }))
    }

    @ViewBuilder
    private var content: some View {
        switch model.status {
        case .opening:
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Theme.bg)
        case let .failed(message):
            ContentUnavailableView(t("common.couldNotStart"), systemImage: "exclamationmark.triangle", description: Text(message))
        case .ready:
            GeometryReader { proxy in ready(proxy) }
        }
    }

    /// The app once the session is open; its own function so the compiler
    /// checks this chain apart from `content`'s switch.
    private func ready(_ proxy: GeometryProxy) -> some View {
        let stacked = Layout.isStacked(proxy.size)
        return container(wide: !stacked, Layout.tabs(width: proxy.size.width))
        .onChange(of: stacked, initial: true) { _, stacked in navigator.workbench = !stacked }
        .onChange(of: scenePhase, initial: true) { _, phase in
            switch phase {
            case .active:
                inbox.refresh()
                ReviewPrompt.shared.opened()
            case .background: ReviewPrompt.shared.left()
            default: break
            }
        }
        .onDeadline(model.today?.nextBoundary) { await model.todayBoundaryReached() }
        .task(id: widgetURL) {
            guard let url = widgetURL else { return }
            defer { if widgetURL == url { widgetURL = nil } }
            do {
                if let route = try await model.widgetRoute(url) {
                    try Task.checkCancellation()
                    openWidget(route)
                }
            } catch is CancellationError {
            } catch {
                NSLog("Widget link: %@", String(describing: error))
            }
        }
        .sheet(item: Binding(
            get: { inbox.transfer },
            set: { _ in }
        ), onDismiss: inbox.refresh) { selection in
            InboxSheet(selection: selection)
        }
        .onChange(of: inbox.error) { _, error in
            if let error {
                model.notices.show(error)
                inbox.error = nil
            }
        }
        .environment(navigator)
        .environment(\.push, PushAction { navigator.push($0) })
        .environment(\.courseZoom, zoom)
        .sheet(item: $calendarFile) { file in
            ShareSheet(url: file.url).presentationDetents([.medium, .large])
        }
        .modifier(AppNoticeLayer(
            blocked: inbox.transfer != nil || calendarFile != nil || campusMapRequest != nil || !web.downloads.isEmpty,
            atToday: navigator.tab == .today && navigator.paths[.today]?.isEmpty != false,
            tabBar: stacked ? max(0, pageBottom - proxy.safeAreaInsets.bottom) : 0,
            connect: {
                navigator.tab = .today
                navigator.open(SettingsRoute.account(.science))
            },
            openSync: {
                navigator.tab = .settings
                navigator.paths[.settings] = NavigationPath()
                navigator.push(SettingsRoute.backup)
            }
        ))
    }

    /// One TabView in every window (slotledger
    /// `approach/ipad-landscape-workstation`): when wide, the desktop's page
    /// rail and school status bar stand around it in place of its tab bar.
    /// Turning the screen never builds a page again, so nothing open or typed
    /// is lost.
    private func container(wide: Bool, _ tabs: [AppTab]) -> some View {
        HStack(spacing: 0) {
            if wide {
                PageRail(selection: selection) { tab in
                    switch tab {
                    case .web: SitePickerRows { pickSite($0) }
                    default: EmptyView()
                    }
                }
                Divider().ignoresSafeArea()
            }
            VStack(spacing: 0) {
                pages(wide: wide, tabs)
                if wide { SchoolStatusBar() }
            }
        }
        .background(Theme.bg)
        // A page the window does not offer falls back to 今日.
        .onChange(of: tabs, initial: true) { _, tabs in
            if !tabs.contains(navigator.tab) { navigator.tab = .today }
        }
        .onChange(of: wide) { sitePress.dismiss() }
    }

    private func pages(wide: Bool, _ tabs: [AppTab]) -> some View {
        ZStack {
            TabView(selection: selection) {
                ForEach(Layout.pages, id: \.self) { tab in
                    Tab(tab.title, systemImage: tab.symbol, value: tab) {
                        page(tab, wide: wide)
                            .environment(\.stackTab, tab)
                            .toolbarVisibility(wide ? .hidden : .automatic, for: .tabBar)
                            .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.bottom } action: { bottom in
                                if tab == navigator.tab { pageBottom = bottom }
                            }
                    }
                    .hidden(!tabs.contains(tab))
                }
            }
            // Long-pressing the ウェブ item raises the site picker over it. The
            // probe sits beside the TabView, so it works before ウェブ is opened.
            .background {
                TabBarLongPress(index: tabs.firstIndex(of: .web) ?? 0) { event in
                    if let choice = sitePress.handle(event) { pickSite(choice) }
                }
                .frame(width: 0, height: 0)
            }
            TabPressPanel(press: sitePress, pick: pickSite) { highlighted, report, pick in
                SitePickerRows(highlighted: highlighted, report: report, pick: pick)
            }
        }
    }

    /// A site picked from the ウェブ tab's panel or the rail row's menu
    /// shows on the ウェブ page; the site already shown there stays on its
    /// page instead of going home.
    private func openWidget(_ route: WidgetRoute) {
        switch route {
        case .course(let id):
            navigator.tab = .today
            navigator.show(CourseRoute(id: id), in: .today)
        case .assignment(let id, _):
            navigator.tab = .today
            navigator.show(AssignmentRoute(id: id), in: .today)
        case .exam(_, _, let date):
            navigator.timetableDate = date
            navigator.tab = .timetable
        case .timetable, .unavailableCourse:
            navigator.tab = .timetable
        case .assignments, .unavailableAssignment:
            navigator.tab = .today
            navigator.show(AssignmentListRoute(), in: .today)
        case .sync:
            navigator.tab = .settings
            navigator.paths[.settings] = NavigationPath()
            navigator.push(SettingsRoute.account(.science))
        }
    }

    private func pickSite(_ choice: SitePick) {
        if case let .site(site) = choice, navigator.tab != .web {
            navigator.tab = .web
            if site == web.tabSite { return }
        }
        web.perform(choice)
    }

    private func export(term: String, _ pick: CalendarExportPick) {
        guard !exportingCalendar, calendarFile == nil else { return }
        exportingCalendar = true
        Task {
            defer { exportingCalendar = false }
            do {
                calendarFile = try await QuarterCalendarFile.write(model: model, term: term, pick: pick)
            } catch {
                model.notices.show(t("settings.main.exportFailedReason", ["reason": AppModel.describe(error)]))
            }
        }
    }

    /// A page in its own stack.
    @ViewBuilder
    private func page(_ tab: AppTab, wide: Bool) -> some View {
        switch tab {
        case .today:
            SplitPage(tab: tab, wide: wide) { open in
                TodayScreen(columns: wide && !open)
            }
        case .lectures:
            SplitPage(tab: tab, wide: wide, empty: navigator.lectureMode == .courses
                ? .init(text: t("common.chooseACourse"), symbol: "books.vertical")
                : .init(text: t("lectures.chooseAnAssignment"), symbol: "checklist")
            ) { _ in
                LecturesScreen(selects: wide)
            }
        case .timetable: PageStack(tab: tab) { TimetableScreen() }
        case .web: PageStack(tab: tab) { WebTabScreen() }
        case .courseInfo: PageStack(tab: tab) { CourseInfoScreen() }
        case .settings: PageStack(tab: tab) { SettingsScreen() }
        }
    }

    /// Tapping the current tab returns it to its root; for ウェブ, to the
    /// shown site's start page.
    private var selection: Binding<AppTab> {
        Binding(
            get: { navigator.tab },
            set: { next in
                if next == navigator.tab {
                    navigator.returnToRoot(next)
                    if next == .web { web.goHome(web.tabSite) }
                }
                navigator.tab = next
            })
    }
}

/// A tab's stack over its path in `Navigator`.
struct PageStack<Root: View>: View {
    let tab: AppTab
    @ViewBuilder let root: Root
    @Environment(Navigator.self) private var navigator

    var body: some View {
        NavigationStack(path: Binding(
            get: { navigator.paths[tab] ?? NavigationPath() }, set: { navigator.paths[tab] = $0 }
        )) {
            root.appDestinations()
        }
    }
}

/// A pushed page. As the first one beside 今日 or 授業 it has nothing to go
/// back to; 今日's closes instead.
private struct StackedPage<Route: Hashable>: ViewModifier {
    let route: Route
    @Environment(Navigator.self) private var navigator
    @Environment(\.stackTab) private var tab

    func body(content: Content) -> some View {
        content
            // Another page in this place starts afresh.
            .id(route)
            .navigationBarBackButtonHidden(beside)
            .toolbar {
                if beside, tab == .today {
                    ToolbarItem(placement: .topBarLeading) {
                        Button(t("common.close"), systemImage: "xmark") { navigator.show(nil, in: tab) }
                    }
                }
            }
            .onAppear { navigator.appeared(route, in: tab) }
    }

    private var beside: Bool {
        navigator.workbench && (tab == .today || tab == .lectures)
            && navigator.first(in: tab).map { AnyHashable($0) == AnyHashable(route) } == true
    }
}

extension View {
    fileprivate func page<Route: Hashable>(
        _ type: Route.Type, @ViewBuilder _ screen: @escaping (Route) -> some View
    ) -> some View {
        navigationDestination(for: type) { route in screen(route).modifier(StackedPage(route: route)) }
    }

    /// Everything a page can push, registered once per stack.
    func appDestinations() -> some View {
        navigationDestination(for: CourseRoute.self) { route in
            CourseDetailScreen(courseId: route.id)
                .modifier(StackedPage(route: route))
                .courseZoomDestination(route.zoom)
        }
        .page(WebRouter.PushedPage.self) { WebPageScreen(page: $0) }
        .page(CourseMarkdownRoute.self) { CourseMarkdownScreen(route: $0) }
        .page(CourseDocumentRoute.self) { CourseDocumentScreen(route: $0) }
        .page(CourseArchiveRoute.self) { CourseArchiveScreen(route: $0) }
        .page(AssignmentListRoute.self) { _ in AssignmentListScreen() }
        .page(AssignmentRecordRoute.self) { _ in RecordScreen() }
        .page(PrintGuideRoute.self) { _ in PrintGuideScreen() }
        .page(AssignmentRoute.self) { AssignmentScreen(assignmentId: $0.id) }
        .page(PastExamsRoute.self) { route in
            PastExamsScreen(courseId: route.courseId)
        }
        .page(ExamSubjectRoute.self) { ExamSubjectScreen(route: $0) }
        .page(ExamDocumentRoute.self) { ExamDocumentScreen(route: $0) }
        .page(ExamRequestRoute.self) { ExamRequestScreen(route: $0) }
        .page(ReviewSubjectRoute.self) { ReviewSubjectScreen(route: $0) }
        .page(ReviewFormRoute.self) { ReviewFormScreen(route: $0) }
        .page(ReviewTakenRoute.self) { _ in ReviewTakenScreen() }
        .page(MyReviewsRoute.self) { _ in MyReviewsScreen() }
        .page(SettingsRoute.self) { SettingsDestination(route: $0) }
    }
}
