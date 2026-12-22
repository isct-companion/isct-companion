import IsctCore
import SwiftUI
import UIKit

/// The About page's secondary pages, as the desktop opens them over its page.
enum AboutPage: Hashable {
    case sources
    case privacy
    case licenses
    case details
}

/// This build, as the About page, the log and the feedback form name it.
enum AppBuild {
    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    static var build: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
    }

    /// The system this build runs on. `systemName` tells iOS from iPadOS,
    /// which share this binary.
    static var device: String {
        let device = UIDevice.current
        return "\(device.systemName) \(device.systemVersion) · \(device.model)"
    }

    /// Core keeps the project's addresses.
    static func url(_ link: ProjectLink) -> URL? {
        URL(string: projectLinkUrl(link: link))
    }
}

/// このアプリについて, as the system Settings' About: the app's name, version
/// and what it is, updates, where the data comes from, privacy, licenses and
/// the ways out; the technical details sit last, behind a row of their own.
/// The same content as the desktop's About page. No sponsor link here: the
/// App Store does not allow one to an outside payment.
struct AboutScreen: View {
    @Environment(\.openURL) private var openURL
    @Environment(AppModel.self) private var model

    var body: some View {
        List {
            Group {
                Section {
                    VStack(spacing: Theme.space3) {
                        Text("IsctCompanion").font(.title.bold()).foregroundStyle(Theme.ink)
                        Text(t("about.versionBuild", ["version": AppBuild.version, "build": AppBuild.build]))
                            .font(.subheadline)
                            .foregroundStyle(Theme.muted)
                            .monospacedDigit()
                        Text(t("about.tagline")).foregroundStyle(Theme.ink)
                        Text(t("about.unofficial")).font(.footnote).foregroundStyle(Theme.muted)
                    }
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, Theme.space4)
                }
                Section {
                    updateRows
                    Button {
                        Guide.showAgain()
                    } label: {
                        Label { Text(t("settings.main.showWelcomeAndTipsAgain")).foregroundStyle(Theme.ink) } icon: {
                            SettingsIcon(symbol: "lightbulb", tint: Theme.muted)
                        }
                    }
                }
                Section {
                    page(.sources, icon: "shippingbox", tint: Theme.ok)
                    page(.privacy, icon: "hand.raised", tint: Theme.accent)
                    page(.licenses, icon: "doc.plaintext", tint: Theme.muted)
                }
                Section {
                    link(.website, t("about.website"), icon: "globe")
                    link(.source, t("about.source"), icon: "chevron.left.forwardslash.chevron.right")
                    if let feedback = URL(string: feedbackFormUrl(version: AppBuild.version, device: AppBuild.device, language: Localizer.shared.language)) {
                        Link(destination: feedback) {
                            Label { Text(t("about.feedback")) } icon: {
                                SettingsIcon(symbol: "bubble.left.and.text.bubble.right", tint: Theme.muted)
                            }
                        }
                    }
                    if let review = ReviewPrompt.page {
                        Link(destination: review) {
                            Label { Text(t("about.rate")) } icon: { SettingsIcon(symbol: "star", tint: Theme.muted) }
                        }
                    }
                }
                Section {
                    page(.details, icon: "wrench.and.screwdriver", tint: Theme.muted)
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("settings.main.about"))
        .navigationBarTitleDisplayMode(.inline)
    }

    private func page(_ page: AboutPage, icon: String, tint: Color) -> some View {
        NavigationLink(value: SettingsRoute.aboutPage(page)) {
            Label { Text(AboutPageScreen.title(page)) } icon: { SettingsIcon(symbol: icon, tint: tint) }
        }
    }

    @ViewBuilder private func link(_ link: ProjectLink, _ title: String, icon: String) -> some View {
        if let url = AppBuild.url(link) {
            Link(destination: url) {
                Label { Text(title) } icon: { SettingsIcon(symbol: icon, tint: Theme.muted) }
            }
        }
    }

    /// The update check: what it found (opening the App Store), or a check
    /// now, and whether this device checks on its own (Core reads
    /// `appUpdateChecks`; absent is on).
    @ViewBuilder private var updateRows: some View {
        if let release = model.availableUpdate {
            HStack {
                Label {
                    Text(t("appUpdate.prompt.available", ["version": release.version])).foregroundStyle(Theme.ink)
                } icon: {
                    SettingsIcon(symbol: "arrow.down.app", tint: Theme.accent)
                }
                Spacer()
                if let button = OpenReleaseButton(release: release, openURL: openURL) {
                    button
                        .font(.subheadline.weight(.semibold))
                        .buttonStyle(CapsuleButtonStyle())
                }
            }
        } else {
            Button {
                Task { await model.checkForUpdate() }
            } label: {
                Label {
                    Text(model.updateCheckFailed ? t("settings.about.updateCheckFailed")
                        : model.upToDate ? t("appUpdate.upToDate") : t("settings.about.checkForUpdates"))
                        .foregroundStyle(Theme.ink)
                } icon: {
                    SettingsIcon(symbol: "arrow.down.app", tint: Theme.muted)
                }
            }
            .disabled(model.checkingUpdate)
        }
        Toggle(isOn: Binding(
            get: { model.preferences?.appUpdateChecks ?? true },
            set: { on in Task { await model.setPreference(.appUpdateChecks(on: on)) } }
        )) {
            Label { Text(t("appUpdate.checkAutomatically")) } icon: {
                SettingsIcon(symbol: "arrow.triangle.2.circlepath", tint: Theme.muted)
            }
        }
    }
}

/// One of the About page's secondary pages.
struct AboutPageScreen: View {
    let page: AboutPage
    @Environment(AppModel.self) private var model
    @State private var logFile: ExportFile?

    static func title(_ page: AboutPage) -> String {
        switch page {
        case .sources: t("about.sources.title")
        case .privacy: t("about.privacy.title")
        case .licenses: t("about.license")
        case .details: t("about.details.title")
        }
    }

    var body: some View {
        List {
            Group {
                switch page {
                case .sources:
                    Section {
                        Text(t("about.sources.school"))
                        Text(t("about.sources.isctData"))
                    } footer: {
                        Text(t("dataNotice.muchOfThisDataIs"))
                    }
                    Section { link(.data, t("about.sources.open")) }
                case .privacy:
                    Section {
                        Text(t("about.privacy.device"))
                        Text(t("about.privacy.credentials"))
                        Text(t("about.privacy.backup"))
                        Text(t("about.privacy.noServer"))
                    }
                    Section { link(.privacy, t("settings.main.privacyPolicy")) }
                case .licenses:
                    Section {
                        Text(t("about.licenses.app"))
                        link(.license, t("about.licenses.text"))
                        link(.notice, t("about.licenses.terms"))
                    }
                case .details:
                    details
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(Self.title(page))
        .navigationBarTitleDisplayMode(.inline)
        .fileExporter(
            isPresented: Binding(get: { logFile != nil }, set: { if !$0 { logFile = nil } }),
            document: logFile, contentType: .plainText,
            defaultFilename: "IsctCompanion-logs-\(AppModel.civil(AppClock.now)).txt"
        ) { _ in logFile = nil }
        .appNoticeFlow(logFile != nil)
    }

    @ViewBuilder private func link(_ link: ProjectLink, _ title: String) -> some View {
        if let url = AppBuild.url(link) { Link(title, destination: url) }
    }

    /// The build and system, which a bug report needs, and the log.
    @ViewBuilder private var details: some View {
        Section {
            LabeledContent(t("settings.about.version"), value: AppBuild.version)
            LabeledContent(t("about.details.build"), value: AppBuild.build)
            LabeledContent(t("about.details.system"), value: AppBuild.device)
            Button(t("settings.schoolAccounts.copy")) {
                UIPasteboard.general.string = "IsctCompanion \(AppBuild.version) (\(AppBuild.build)) · \(AppBuild.device)"
                model.notices.show(t("settings.credentialImport.copied"))
            }
        } footer: {
            Text(t("about.details.hint"))
        }
        Section(t("settings.main.applicationLogs")) {
            Button(t("settings.main.saveToFile")) { saveLogs() }
            Button(t("settings.schoolAccounts.copy")) { copyLogs() }
        }
    }

    /// Core formats and redacts the log; the shell only names its build.
    private static func logText() throws -> String {
        try exportApplicationLogs(about: "IsctCompanion \(AppBuild.version) · \(AppBuild.device)")
    }

    private func saveLogs() {
        do {
            logFile = ExportFile(data: Data(try Self.logText().utf8))
        } catch {
            model.notices.show(t("settings.main.exportFailedReason", ["reason": AppModel.describe(error)]))
        }
    }

    private func copyLogs() {
        do {
            UIPasteboard.general.string = try Self.logText()
            model.notices.show(t("settings.credentialImport.copied"))
        } catch {
            model.notices.show(t("settings.otp.copyFailed"))
        }
    }
}
