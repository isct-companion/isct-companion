import IsctCore
import SwiftUI

/// The fields two devices both changed, while the person chose to be asked:
/// Core lists them, and the newer value stays in use until one is picked.
struct SyncConflictsSection: View {
    let conflicts: [SyncConflict]
    let keep: (SyncConflict, SyncChoice) -> Void

    var body: some View {
        ForEach(Array(conflicts.enumerated()), id: \.element.key) { index, conflict in
            Section {
                ForEach(Array(conflict.choices.enumerated()), id: \.element.edit) { place, choice in
                    row(conflict, choice, inUse: place == 0)
                }
            } header: {
                if index == 0 { Text(t("syncConflicts.title")) }
            } footer: {
                if index == conflicts.count - 1 { Text(t("syncConflicts.footer")) }
            }
        }
    }

    private func row(_ conflict: SyncConflict, _ choice: SyncChoice, inUse: Bool) -> some View {
        Button { keep(conflict, choice) } label: {
            VStack(alignment: .leading, spacing: Theme.space1) {
                HStack(spacing: Theme.space2) {
                    Text([conflict.subject, t("syncConflicts.field.\(conflict.field)")]
                        .compactMap { $0 }.joined(separator: " · "))
                        .foregroundStyle(Theme.ink)
                    Spacer()
                    value(choice.value)
                }
                Text(([
                    t(choice.thisDevice ? "syncConflicts.thisDevice" : "syncConflicts.otherDevice"),
                    Format.due(choice.at),
                ] + (inUse ? [t("syncConflicts.inUse")] : [])).joined(separator: " · "))
                    .font(.subheadline).foregroundStyle(Theme.muted)
            }
        }
    }

    @ViewBuilder private func value(_ value: SyncValue) -> some View {
        switch value {
        case let .text(text): Text(text)
        case let .color(color):
            Circle().fill(Color(hex: color)).frame(width: 18, height: 18).accessibilityLabel(color)
        case let .named(name): Text(t("syncConflicts.value.\(name)"))
        case .unshown: EmptyView()
        }
    }
}

extension SyncConflict {
    fileprivate var key: String { [table, id, unit].joined(separator: "/") }
}
