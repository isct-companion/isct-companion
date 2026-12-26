import IsctCore
import SwiftUI
import TipKit
import UIKit

/// Settings pages, pushed onto whichever page's stack opened them, as the
/// desktop's settings sections are pages of their own. A group with more than
/// two controls gets a page; smaller ones stay on the root list.
enum SettingsRoute: Hashable {
    case account(SchoolAuthProfile)
    case notifications
    case assignmentLeads
    case studyProfile
    case identity
    case dataUpdates
    case backup
    case cloudBackups
    case siteStyles
    case siteStyle(SchoolSite)
    case about
    case aboutPage(AboutPage)
    case reset(ResetKind)
}

struct SettingsDestination: View {
    let route: SettingsRoute

    var body: some View {
        switch route {
        case let .account(profile):
            AccountScreen(profile: profile, name: profile == .science ? "Science Tokyo" : t("settings.main.tokyoTechFormer"))
        case .notifications:
            NotificationsScreen()
        case .assignmentLeads:
            AssignmentLeadsScreen()
        case .studyProfile:
            StudyProfileScreen()
        case .identity:
            IdentityScreen()
        case .dataUpdates:
            DataUpdatesScreen()
        case .backup:
            BackupScreen()
        case .cloudBackups:
            CloudBackupsScreen()
        case .siteStyles:
            SiteStylesScreen()
        case let .siteStyle(site):
            SiteStyleScreen(site: site)
        case .about:
            AboutScreen()
        case let .aboutPage(page):
            AboutPageScreen(page: page)
        case let .reset(kind):
            ResetScreen(kind: kind)
        }
    }
}

/// 設定: the desktop settings sections that apply on a phone — school
/// accounts, reminders, study profile, data updates, backup, language, the
/// ウェブ tab, About and reset.
/// Planning, calendars, folders and developer settings stay on desktop.
struct SettingsScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(WebRouter.self) private var web
    @AppStorage(SchoolBrowserHost.textScaleKey) private var textScale = 115
    @State private var firstSite = WebRouter.firstSite

    var body: some View {
        // The title at the content's gutter as the other tabs draw theirs,
        // so it does not jump sideways when the iPad rail switches pages.
        VStack(spacing: 0) {
        PageHeader(t("common.settings"))
        List {
            Group {
                Section(t("settings.main.schoolAccounts")) {
                    NavigationLink(value: SettingsRoute.account(.science)) {
                        accountRow(.science, "Science Tokyo", model.syncSource("lms")?.lastUpdated)
                    }
                    NavigationLink(value: SettingsRoute.account(.tokyoTech)) {
                        accountRow(.tokyoTech, t("settings.main.tokyoTechFormer"), model.syncSource("kyomu")?.lastUpdated)
                    }
                }
                Section {
                    CampusWifiRow()
                    NavigationLink(value: SettingsRoute.notifications) {
                        row(t("common.notifications"), notificationSummary, icon: "bell.fill", tint: Theme.danger)
                    }
                    NavigationLink(value: SettingsRoute.studyProfile) {
                        row(t("settings.main.studyProfile"), nil, icon: "graduationcap.fill", tint: Theme.accent)
                    }
                    NavigationLink(value: SettingsRoute.identity) {
                        row(t("identity.title"), nil, icon: "person.badge.key.fill", tint: Theme.accent)
                    }
                    NavigationLink(value: SettingsRoute.dataUpdates) {
                        row(t("settings.main.dataUpdates"), dataSummary, icon: "arrow.triangle.2.circlepath", tint: Theme.ok)
                    }
                    NavigationLink(value: SettingsRoute.backup) {
                        row(t("settings.main.backup"), backupSummary, icon: "icloud.fill", tint: Theme.accent)
                    }
                }
                ThemeSection()
                LanguageSection()
                MapSection()
                Section(t("common.web")) {
                    Picker(selection: $textScale) {
                        ForEach(SchoolBrowserHost.textScales, id: \.self) { Text("\($0)%").tag($0) }
                    } label: {
                        Label { Text(t("web.pageZoom")) } icon: { SettingsIcon(symbol: "textformat.size", tint: Theme.muted) }
                    }
                    Picker(selection: $firstSite) {
                        ForEach(WebRouter.tabSites, id: \.self) { Text(WebRouter.name($0)).tag($0) }
                    } label: {
                        Label { Text(t("settings.main.firstSite")) } icon: { SettingsIcon(symbol: "globe", tint: Theme.accent) }
                    }
                }
                Section {
                    NavigationLink(value: SettingsRoute.siteStyles) {
                        row(t("settings.siteStyles.title"), nil, icon: "wand.and.stars", tint: Theme.muted)
                    }
                }
                // As the system Settings: one row for the app, whose page
                // holds the version, updates, tips, links and the logs.
                Section {
                    NavigationLink(value: SettingsRoute.about) {
                        LabeledContent {
                            Text(AppBuild.version)
                        } label: {
                            Label { Text("IsctCompanion") } icon: { SettingsIcon(symbol: "info", tint: Theme.muted) }
                        }
                    }
                } header: {
                    Text(t("settings.main.about"))
                } footer: {
                    // Where the widgets are, once, instead of in the welcome sheet.
                    Text(t("widget.addOnPhone"))
                }
                // Destructive rows last, as in the system Settings.
                Section(t("settings.reset.group")) {
                    NavigationLink(value: SettingsRoute.reset(.schoolCaches)) {
                        row(t("settings.reset.caches.title"), t("settings.reset.caches.hint"), icon: "arrow.counterclockwise", tint: Theme.warn)
                    }
                    NavigationLink(value: SettingsRoute.reset(.everything)) {
                        row(t("settings.reset.full.title"), t("settings.reset.full.hint"), icon: "exclamationmark.arrow.triangle.2.circlepath", tint: Theme.danger)
                            .foregroundStyle(Theme.danger)
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .pageListMargins()
        }
        .background(Theme.bg)
        // Names the back button of the pages it pushes; the bar itself is hidden.
        .navigationTitle(t("common.settings"))
        .toolbar(.hidden, for: .navigationBar)
        .onChange(of: textScale) { _, percent in web.browser.setTextScale(percent) }
        .onChange(of: firstSite) { _, site in WebRouter.firstSite = site }
    }

    private func row(_ title: String, _ detail: String?, icon: String, tint: Color) -> some View {
        Label {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(title)
                if let detail { Text(detail).font(.subheadline).foregroundStyle(Theme.muted) }
            }
        } icon: {
            SettingsIcon(symbol: icon, tint: tint)
        }
    }

    private var notificationSummary: String {
        guard let choices = model.preferences?.notifications else { return t("settings.main.off") }
        var parts: [String] = []
        if choices.classes {
            parts.append(t("settings.main.classesLead", ["lead": ReminderLeads.label(Int(choices.classLeadMinutes))]))
        }
        if choices.exams {
            parts.append(t("settings.main.examsLead", ["lead": ReminderLeads.label(Int(choices.examLeadMinutes))]))
        }
        if choices.assignments {
            parts.append(t("settings.main.assignmentsCount", ["count": choices.assignmentLeadMinutes.count]))
        }
        return parts.isEmpty ? t("settings.main.off") : parts.joined(separator: " · ")
    }

    /// Off, not syncing on its own, or when a connected cloud last synced.
    private var backupSummary: String {
        let enabled = model.backup.state?.providers.filter(\.enabled) ?? []
        guard !enabled.isEmpty else { return t("settings.main.off") }
        guard model.backup.state?.automatic == true else { return t("settings.backup.notAutomatic") }
        let synced = enabled.compactMap(\.lastSyncedAt)
            .max { (AppModel.date($0) ?? .distantPast) < (AppModel.date($1) ?? .distantPast) }
        return synced.map { t("settings.backup.syncedDate", ["date": Format.due($0)]) }
            ?? t("settings.backup.waitingForTheFirstSync")
    }

    private var dataSummary: String {
        model.preferences?.allowCellular == true ? t("settings.main.updateOnCellularData") : t("settings.main.updatesAutomaticallyOnWiFi")
    }

    /// An account with its session as Core reports it, and a paused site.
    private func accountRow(_ profile: SchoolAuthProfile, _ name: String, _ lastRun: String?) -> some View {
        let session = model.profileSession(profile)
        let state = session?.state ?? .notConfigured
        let text: String =
            if state == .normal, session?.presentation.recovery.isEmpty == true, let lastRun {
                t("settings.main.connectedUpdatedTime", ["time": Format.due(lastRun)])
            } else if let session {
                SchoolSessionText.line(session)
            } else {
                t("common.notConnected")
            }
        return HStack(spacing: Theme.rowGap) {
            Circle().fill(Self.tint(state)).frame(width: 8, height: 8)
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(name)
                Text(text).font(.subheadline).foregroundStyle(Theme.muted)
                if let maintenance = session?.maintenance {
                    Text(SchoolSessionText.maintenance(maintenance, profile: profile))
                        .font(.footnote)
                        .foregroundStyle(Theme.warn)
                }
            }
        }
    }

    private static func tint(_ state: SchoolSessionState) -> Color {
        switch state {
        case .notConfigured: Theme.line
        case .signingIn: Theme.muted
        case .normal: Theme.ok
        case .needsWeb, .unavailable: Theme.warn
        case .refused: Theme.danger
        }
    }
}

/// The row icon: the symbol in a token role on a soft square of the same
/// role, never a system rainbow colour: accent for preferences, ok for data,
/// warn and danger for caution, muted for utilities. Solid squares in these
/// deep roles, half of them grey, made the list look heavy.
struct SettingsIcon: View {
    let symbol: String
    let tint: Color
    /// The system Settings icon's square, grown with Dynamic Type as the
    /// symbol in it does.
    @ScaledMetric(relativeTo: .subheadline) private var side: CGFloat = 29

    var body: some View {
        Image(systemName: symbol)
            .font(.subheadline.weight(.medium))
            .symbolVariant(.fill)
            .foregroundStyle(tint)
            .frame(width: side, height: side)
            .background(tint.opacity(0.14), in: RoundedRectangle(cornerRadius: Theme.radiusControl, style: .continuous))
    }
}
