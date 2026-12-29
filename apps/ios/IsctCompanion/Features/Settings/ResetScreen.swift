import IsctCore
import SwiftUI

/// Core's two reset scopes, as the pages that confirm them.
enum ResetKind: Hashable {
    case schoolCaches, everything
}

/// Settings → Reset, the desktop's `ResetSettings` as a page: clear the school
/// caches and read them again, or return this device to its first-launch
/// state. It lists what goes and what stays, with Core's estimate of the
/// space freed; a full reset asks once more before it runs. Settings' entry
/// says what each is for, so the page does not repeat it. Core decides what
/// each scope removes.
struct ResetScreen: View {
    let kind: ResetKind
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var signOutWeb = false
    @State private var deleteDownloads = false
    @State private var restore = true
    @State private var estimate: Estimate = .estimating
    @State private var resetting = false
    @State private var failure: String?

    private enum Estimate {
        case estimating, unavailable, bytes(UInt64)
    }

    /// What every reset removes; the item keys live under `settings.reset.item`.
    private static let schoolCaches = ["settings.reset.item.schoolData", "settings.reset.item.catalog", "settings.reset.item.references", "settings.reset.item.syncRecords", "settings.reset.item.lmsToken"]

    private var everything: Bool { kind == .everything }
    private var cloudOn: Bool { model.backup.state?.providers.contains { $0.enabled } == true }

    private var deletes: [String] {
        everything
            ? Self.schoolCaches + ["settings.reset.item.webSession", "settings.reset.item.userData", "settings.reset.item.settings", "settings.reset.item.logins"]
            : Self.schoolCaches + extras
    }

    /// What the person ticked beyond the caches themselves.
    private var extras: [String] {
        (signOutWeb ? ["settings.reset.item.webSession"] : []) + (deleteDownloads ? ["settings.reset.item.downloads"] : [])
    }

    private var keeps: [String] {
        everything
            ? ["settings.reset.item.downloads", "settings.reset.item.cloud", "settings.reset.item.logs"]
            : ["settings.reset.item.userData", "settings.reset.item.settings", "settings.reset.item.logins"] + (signOutWeb ? [] : ["settings.reset.item.webSession"]) + (deleteDownloads ? [] : ["settings.reset.item.downloads"])
    }

    private var request: ResetRequest {
        everything ? .everything : .schoolCaches(signOutWeb: signOutWeb, deleteDownloads: deleteDownloads)
    }

    private var confirmLabel: String {
        t(everything ? "settings.reset.full.confirm" : "settings.reset.caches.confirm")
    }

    var body: some View {
        Form {
            Group {
                if let failure { ProblemBanner(text: failure) }
                if !everything {
                    Section {
                        option(t("settings.reset.caches.signOut"), t("settings.reset.caches.signOutHint"), $signOutWeb)
                        option(t("settings.reset.caches.downloads"), t("settings.reset.caches.downloadsHint"), $deleteDownloads)
                    }
                }
                items("settings.reset.deletes", deletes, icon: "trash", tint: Theme.danger)
                items("settings.reset.keeps", keeps, icon: "checkmark", tint: Theme.accent)
                Section {
                    LabeledContent(t("settings.reset.freed"), value: freed)
                }
                if everything, cloudOn {
                    Section(t("settings.reset.full.cloudQuestion")) {
                        Picker(t("settings.reset.full.cloudQuestion"), selection: $restore) {
                            choice(t("settings.reset.full.restore"), t("settings.reset.full.restoreHint")).tag(true)
                            choice(t("settings.reset.full.newDevice"), t("settings.reset.full.newDeviceHint")).tag(false)
                        }
                        .pickerStyle(.inline)
                        .labelsHidden()
                    }
                }
                Section {
                    Button(role: .destructive) {
                        if everything {
                            model.notices.confirm(title: t("settings.reset.full.title"),
                                                  message: t("settings.reset.full.acknowledge"),
                                                  action: confirmLabel, destructive: true,
                                                  cancelLabel: t("settings.reset.cancel")) {
                                Task { await reset() }
                            }
                        } else if !extras.isEmpty {
                            // Signing out or deleting downloads goes past
                            // what a cache clear takes, so it asks once.
                            model.notices.confirm(title: t("settings.reset.caches.title"),
                                                  message: t("settings.reset.caches.alsoDeletes", [
                                                      "items": extras.map { "• \(t($0))" }.joined(separator: "\n"),
                                                  ]),
                                                  action: confirmLabel, destructive: true,
                                                  cancelLabel: t("settings.reset.cancel")) {
                                Task { await reset() }
                            }
                        } else {
                            Task { await reset() }
                        }
                    } label: {
                        if resetting { Text(t("settings.reset.resetting")) } else { Text(confirmLabel) }
                    }
                    .disabled(resetting)
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t(everything ? "settings.reset.full.title" : "settings.reset.caches.title"))
        .navigationBarTitleDisplayMode(.inline)
        .disabled(resetting)
        .interactiveDismissDisabled(resetting)
        .navigationBarBackButtonHidden(resetting)
        // Signing out frees no space, so only the downloads option re-estimates.
        .task(id: deleteDownloads) {
            estimate = .estimating
            let preview = await model.resetPreview(
                everything ? .everything : .schoolCaches(signOutWeb: false, deleteDownloads: deleteDownloads))
            guard !Task.isCancelled else { return }
            estimate = preview.map { .bytes($0.freedBytes) } ?? .unavailable
        }
        .appNoticeFlow(resetting)
    }

    private var freed: String {
        switch estimate {
        case .estimating: t("settings.reset.estimating")
        case .unavailable: "–"
        case let .bytes(bytes): Int64(clamping: bytes).formatted(.byteCount(style: .file).locale(Localizer.shared.locale))
        }
    }

    private func reset() async {
        let restoring = everything && cloudOn && restore
        failure = nil
        resetting = true
        defer { resetting = false }
        do {
            try await model.reset(request)
        } catch {
            failure = Self.failure(error)
            return
        }
        if restoring {
            do {
                try await model.backup.restoreAfterReset()
            } catch {
                model.notices.show(t("settings.reset.full.restoreFailed"))
                dismiss()
                return
            }
        }
        model.notices.show(t(everything ? "settings.reset.full.done" : "settings.reset.caches.done"))
        dismiss()
    }

    private static func failure(_ error: Error) -> String {
        let text = AppModel.describe(error)
        return text.isEmpty ? t("settings.reset.failed") : text
    }

    private func option(_ title: String, _ hint: String, _ isOn: Binding<Bool>) -> some View {
        Toggle(isOn: isOn) {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(title)
                Text(hint).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
    }

    private func choice(_ title: String, _ hint: String) -> some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            Text(title)
            Text(hint).font(.footnote).foregroundStyle(Theme.muted)
        }
    }

    private func items(_ title: String, _ keys: [String], icon: String, tint: Color) -> some View {
        Section(t(title)) {
            ForEach(keys, id: \.self) { key in
                Label {
                    Text(t(key))
                } icon: {
                    Image(systemName: icon).foregroundStyle(tint)
                }
            }
        }
    }
}
