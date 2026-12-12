import IsctCore
import SwiftUI

/// What restoring a version changes, as a diff: what comes back, what reads
/// differently and what goes. Core names every item and value.
struct RestoreDiffSheet: View {
    let title: String
    let preview: RestorePreview
    let restore: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                // Too long for the bar between its two buttons.
                Section {} header: {
                    Text(title).font(.headline).foregroundStyle(Theme.ink).textCase(nil)
                }
                ForEach(Array(preview.changes.sections.enumerated()), id: \.offset) { _, section in
                    self.section(section)
                }
                Section {} footer: {
                    VStack(alignment: .leading, spacing: Theme.space4) {
                        Text(t("restorePreview.everyDevice"))
                        if preview.unsaved { Text(t("settings.backup.restoreIsFinal")).foregroundStyle(Theme.danger) }
                    }
                }
            }
            .themedList()
            .navigationTitle(t("settings.backup.cloudBackups"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.restore"), role: .destructive) {
                        dismiss()
                        restore()
                    }
                    .tint(Theme.danger)
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func section(_ section: RestoreSection) -> some View {
        // The sign before an item, as a diff marks its lines.
        let (sign, tint): (String, Color) = switch section.effect {
        case .returned: ("plus", Theme.ok)
        case .changed: ("pencil", Theme.accent)
        case .removed: ("minus", Theme.danger)
        }
        return Section {
            ForEach(Array(section.items.enumerated()), id: \.offset) { _, item in
                Label { row(item) } icon: { Image(systemName: sign).foregroundStyle(tint) }
            }
        } header: {
            show(section.title)
        }
        .themedRows()
    }

    private func row(_ item: RestoreItem) -> some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            show(item.name)
            (item.detail.map { Text("\(show(item.category)) · \(show($0))") } ?? show(item.category))
                .font(.subheadline).foregroundStyle(Theme.muted)
            ForEach(Array(item.fields.enumerated()), id: \.offset) { _, field in
                if let text = change(field) { text.font(.subheadline) }
            }
        }
    }

    /// `Room  W9-101 → W9-324`. Without values (a style sheet) the part alone.
    private func change(_ field: RestoreField) -> Text? {
        let name = field.name.map(show)
        guard !field.before.isEmpty || !field.after.isEmpty else { return name }
        let before = side(field.before).strikethrough().foregroundStyle(Theme.muted)
        let values = Text("\(before) → \(side(field.after))")
        return name.map { Text("\($0)  \(values)") } ?? values
    }

    private func side(_ words: [RestoreText]) -> Text {
        guard let first = words.first else { return Text(t("restorePreview.default")) }
        return words.dropFirst().reduce(show(first)) { Text("\($0) \(show($1))") }
    }

    private func show(_ value: RestoreText) -> Text {
        switch value {
        case let .text(text): Text(text)
        case let .label(key): Text(t(key))
        case let .date(date): Text(Format.dayTitle(date))
        case let .color(color): Text(Image(systemName: "circle.fill")).foregroundStyle(Color(hex: color))
        }
    }
}
