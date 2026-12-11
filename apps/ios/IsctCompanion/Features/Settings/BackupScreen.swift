import IsctCore
import SwiftUI
import UniformTypeIdentifiers

/// バックアップ: the desktop's Backup settings on the phone. iCloud carries the
/// same record the Mac app writes and Google Drive the one every platform
/// writes, so any device sharing a provider loads the others' data; a backup
/// file moves data between any two devices. Core owns every rule
/// (what uploads, how copies merge, what a restore keeps); this renders its
/// journal and forwards the person's choices.
struct BackupScreen: View {
    @Environment(AppModel.self) private var model
    @State private var busy = false
    @State private var exporting: ExportFile?
    @State private var importing = false
    @State private var failure: String?
    @State private var showOlder = false
    @State private var conflicts: [SyncConflict] = []

    private var state: SyncState? { model.backup.state }
    private var providers: [ProviderState] { state?.providers ?? [] }
    private var driveOn: Bool { providers.contains { $0.provider == .googleDrive && $0.enabled } }
    private var locked: Bool { busy || state?.syncing == true }

    var body: some View {
        Form {
            Group {
                if let message = failure ?? model.backup.failure {
                    ProblemBanner(text: message)
                }
                syncSection
                SyncConflictsSection(conflicts: conflicts) { conflict, choice in
                    Task {
                        await model.resolveSyncConflict(conflict, keep: choice.edit)
                        conflicts = await model.syncConflicts()
                    }
                }
                // As on the desktop: with Drive on, school logins can follow in an
                // encrypted file, for devices without iCloud Keychain.
                if driveOn { BackupCredentials { failure = $0 } }
                // Core merges the clouds' copies and thins them (cloud_sync::history).
                if let history = state?.history, !history.isEmpty {
                    let older = history.filter(\.older).count
                    Section {
                        ForEach(showOlder ? history : history.filter { !$0.older }, id: \.id) { version in
                            restoreRow(
                                Format.due(version.savedAt),
                                detail: ([version.device] + version.providers.map(Self.name)).joined(separator: " · "),
                                id: version.id, savedAt: version.savedAt)
                        }
                        if older > 0 && !showOlder {
                            Button(t("settings.backup.showOlderVersions", ["count": older])) { showOlder = true }
                        }
                    } header: {
                        Text(t("settings.backup.earlierVersions"))
                    } footer: {
                        Text(t("settings.backup.historyKeepsRecentDailyWeekly"))
                    }
                }
                Section {
                    Button(t("settings.backup.export")) { Task { await export() } }
                    Button(t("settings.backup.import")) { importing = true }
                } header: {
                    Text(t("settings.backup.backupFile"))
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("settings.main.backup"))
        .navigationBarTitleDisplayMode(.inline)
        .disabled(busy)
        .task { await model.backup.refresh() }
        .task(id: model.contentRevision) { conflicts = await model.syncConflicts() }
        .fileExporter(
            isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }),
            document: exporting, contentType: .json, defaultFilename: "IsctCompanion.json"
        ) { _ in exporting = nil }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { result in
            guard case let .success(url) = result else { return }
            model.notices.confirm(title: t("settings.backup.restoreThisFileOnAll"),
                                  action: t("common.restore"), destructive: true) {
                Task { await importFile(url) }
            }
        }
        .appNoticeFlow(busy || importing || exporting != nil)
    }

    @ViewBuilder private var syncSection: some View {
        Section {
            ForEach(providers, id: \.provider) { provider in
                Toggle(isOn: Binding(
                    get: { provider.enabled },
                    set: { on in run { await model.backup.setEnabled(provider.provider, on) } })
                ) {
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(Self.name(provider.provider))
                        if let detail = detail(provider) {
                            Text(detail).font(.subheadline)
                                .foregroundStyle(provider.error == nil ? Theme.muted : Theme.danger)
                        }
                    }
                }
                .disabled(locked)
            }
            if providers.contains(where: \.enabled) {
                Toggle(isOn: Binding(
                    get: { state?.automatic ?? false },
                    set: { on in run { await model.backup.setAutomatic(on) } })
                ) {
                    // iCloud is on from the start, so off has to say that nothing syncs.
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(t("settings.backup.syncAutomatically"))
                        Text(t(state?.automatic == true
                            ? "settings.backup.pullsOtherDevicesChangesWhen" : "settings.backup.uploadAndPullByHand"))
                            .font(.subheadline).foregroundStyle(Theme.muted)
                    }
                }
                .disabled(locked)
                Picker(t("settings.backup.onConflict"), selection: Binding(
                    get: { model.preferences?.syncConflicts ?? "latest" },
                    set: { value in Task { await model.setPreference(.syncConflicts(value: value)) } })
                ) {
                    Text(t("settings.backup.onConflictLatest")).tag("latest")
                    Text(t("settings.backup.onConflictAsk")).tag("ask")
                }
                HStack {
                    Button(t("settings.backup.upload")) { run { await model.backup.sync(.upload) } }
                        .buttonStyle(.borderless)
                    Spacer()
                    if state?.syncing == true {
                        ProgressView()
                        Text(t("settings.backup.syncing")).foregroundStyle(Theme.muted)
                        Spacer()
                    }
                    Button(t("settings.backup.pull")) { run { await model.backup.sync(.pull) } }
                        .buttonStyle(.borderless)
                }
                .disabled(locked)
            }
        } header: {
            Text(t("settings.backup.sync"))
        } footer: {
            // iCloud Keychain works whatever is on above.
            Text([t("settings.backup.schoolLoginsSyncWithICloud"), driveOn ? nil : t("settings.backup.loginsWithDrive")]
                .compactMap { $0 }.joined(separator: "\n"))
        }
    }

    private static func name(_ provider: CloudProvider) -> String {
        switch provider {
        case .icloud: "iCloud"
        case .googleDrive: "Google Drive"
        }
    }

    private func detail(_ provider: ProviderState) -> String? {
        // The provider's own reason (signed out, declined sign-in, offline):
        // without it every failure looks the same. A declined sign-in leaves
        // the switch off with its reason.
        if let error = provider.error {
            return t("settings.backup.couldNotUpdateThisCloud") + "\n" + error
        }
        guard provider.enabled else { return nil }
        return provider.lastSyncedAt.map { t("settings.backup.syncedDate", ["date": Format.due($0)]) }
            ?? t(state?.automatic == true ? "settings.backup.waitingForTheFirstSync" : "settings.backup.notAutomatic")
    }

    private func restoreRow(_ title: String, detail: String?, id: String, savedAt: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(title)
                if let detail { Text(detail).font(.subheadline).foregroundStyle(Theme.muted) }
            }
            Spacer()
            Button(t("common.restore")) {
                model.notices.confirm(
                    title: t("settings.backup.restoreTheVersionFromDate", ["date": Format.due(savedAt)]),
                    action: t("common.restore"), destructive: true
                ) {
                    run {
                        do {
                            try await model.backup.restore(id)
                            model.notices.show(t("settings.backup.restoredTheEarlierVersion"))
                        } catch { failure = AppModel.describe(error) }
                    }
                }
            }
            .buttonStyle(.borderless)
            // Core refuses a restore while a transfer is unfinished.
            .disabled(locked)
        }
    }

    private func run(_ work: @escaping () async -> Void) {
        Task {
            failure = nil
            busy = true
            await work()
            busy = false
        }
    }

    private func export() async {
        guard let text = await model.backup.export() else { return }
        exporting = ExportFile(data: Data(text.utf8))
    }

    private func importFile(_ url: URL) async {
        failure = nil
        busy = true
        defer { busy = false }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            try await model.backup.importBackup(try Data(contentsOf: url))
            model.notices.show(t("settings.backup.backupRestored"))
        } catch {
            failure = t("settings.backup.importFailedReason", ["reason": AppModel.describe(error)])
        }
    }
}

/// An exported file (workspace backup, application logs), handed to the
/// system's save sheet.
struct ExportFile: FileDocument {
    static let readableContentTypes: [UTType] = [.json, .plainText]
    let data: Data

    init(data: Data) { self.data = data }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}
