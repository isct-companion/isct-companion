import IsctCore
import SwiftUI

/// クラウドバックアップ: the versions the clouds keep, newest first, to restore
/// one. Core merges the clouds' copies and thins them (cloud_sync::history).
struct CloudBackupsScreen: View {
    @Environment(AppModel.self) private var model
    @State private var busy = false
    /// The version being compared with this device.
    @State private var comparing: String?
    /// The compared version, for the person to restore or leave.
    @State private var offer: Offer?

    private struct Offer: Identifiable {
        let id: String
        let title: String
        let preview: RestorePreview
    }

    private var state: SyncState? { model.backup.state }

    var body: some View {
        Form {
            Section {
                ForEach(state?.history ?? [], id: \.id) { version in
                    row(version)
                }
            } footer: {
                Text(t("settings.backup.historyKeepsRecentDailyWeekly"))
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("settings.backup.cloudBackups"))
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.backup.refresh() }
        .sheet(item: $offer) { offer in
            RestoreDiffSheet(title: offer.title, preview: offer.preview) { restore(offer.id) }
        }
        .appNoticeFlow(busy || offer != nil)
    }

    private func row(_ version: CloudHistoryEntry) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(Format.due(version.savedAt))
                Text(([version.device] + version.providers.map(BackupScreen.name)).joined(separator: " · "))
                    .font(.subheadline).foregroundStyle(Theme.muted)
            }
            Spacer()
            Button(t(comparing == version.id ? "restorePreview.comparing" : "common.restore")) { compare(version) }
            .buttonStyle(.borderless)
            // Core refuses a restore while a transfer is unfinished.
            .disabled(busy || state?.syncing == true)
        }
    }

    /// Shows what would change before anything does.
    private func compare(_ version: CloudHistoryEntry) {
        run {
            comparing = version.id
            defer { comparing = nil }
            guard let preview = try await model.backup.previewRestore(version.id) else { return }
            let title = t("restorePreview.title", ["date": Format.due(version.savedAt)])
            let changes = preview.changes
            if changes.returned.isEmpty, changes.changed.isEmpty, changes.removed.isEmpty {
                model.notices.inform(
                    title: title, message: t("restorePreview.same"), closeLabel: t("restorePreview.close"))
            } else {
                offer = Offer(id: version.id, title: title, preview: preview)
            }
        }
    }

    private func restore(_ id: String) {
        run {
            try await model.backup.restore(id)
            model.notices.show(t("settings.backup.restoredTheEarlierVersion"))
        }
    }

    private func run(_ work: @escaping () async throws -> Void) {
        Task {
            busy = true
            do { try await work() } catch { model.notices.show(AppModel.describe(error)) }
            busy = false
        }
    }
}
