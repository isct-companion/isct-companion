import IsctCore
import SwiftUI
import UniformTypeIdentifiers

/// Copies a secret: kept off Universal Clipboard, and gone at `expiresAt`, by
/// default after the time Core gives a copied secret.
func copySecret(_ text: String, expiresAt: Date = Date().addingTimeInterval(TimeInterval(copiedSecretSeconds()))) {
    UIPasteboard.general.setItems(
        [[UTType.utf8PlainText.identifier: text]],
        options: [.localOnly: true, .expirationDate: expiresAt])
}

/// A saved secret a page can show or copy. Core reads it only after the
/// phone confirmed its owner; once shown, copying it asks nothing more.
@MainActor @Observable
final class SavedSecretAccess {
    let secret: SavedSecret
    /// The plain text while it is shown.
    private(set) var value: String?
    /// The system's prompt is open.
    private(set) var busy = false
    private(set) var copied = false

    init(_ secret: SavedSecret) { self.secret = secret }

    func hide() { value = nil }

    func toggle(_ model: AppModel) {
        if value != nil { hide() } else { read(model) { self.value = $0 } }
    }

    func copy(_ model: AppModel) {
        if let value { finishCopy(value) } else { read(model) { self.finishCopy($0) } }
    }

    private func finishCopy(_ text: String) {
        copySecret(text)
        copied = true
        Task {
            try? await Task.sleep(for: .seconds(2))
            copied = false
        }
    }

    private func read(_ model: AppModel, _ done: @escaping @MainActor (String) -> Void) {
        guard !busy else { return }
        busy = true
        Task {
            do {
                done(try await model.readSavedSecret(secret))
            } catch SdkError.Cancelled {
                // The person closed the system's prompt.
            } catch {
                model.notices.show(AppModel.describe(error))
            }
            busy = false
        }
    }
}

extension View {
    /// Hides the page's saved secrets once the app leaves the front. Face ID
    /// itself only makes the scene inactive, so that does not count.
    func hidesSecrets(_ secrets: SavedSecretAccess...) -> some View {
        modifier(HidesSecrets(secrets: secrets))
    }
}

private struct HidesSecrets: ViewModifier {
    let secrets: [SavedSecretAccess]
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content.onChange(of: scenePhase) { _, phase in
            if phase == .background { secrets.forEach { $0.hide() } }
        }
    }
}

/// The eye that shows or hides a secret.
struct RevealButton: View {
    let shown: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(Theme.muted)
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(t(shown ? "common.hidePassword" : "common.showPassword"))
    }
}

/// The copy button beside a secret.
struct SecretCopyButton: View {
    let copied: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: copied ? "checkmark" : "doc.on.doc").foregroundStyle(Theme.muted)
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(t(copied ? "settings.credentialImport.copied" : "settings.schoolAccounts.copy"))
    }
}

/// The eye and the copy button of a saved secret.
struct SavedSecretButtons: View {
    let saved: SavedSecretAccess
    @Environment(AppModel.self) private var model

    var body: some View {
        Group {
            RevealButton(shown: saved.value != nil) { saved.toggle(model) }
            SecretCopyButton(copied: saved.copied) { saved.copy(model) }
        }
        .disabled(saved.busy)
    }
}

/// The one password field, with an eye to check what is typed. With `saved`
/// an empty field stands for the saved password: the eye and the copy button
/// then reach that one, and the first edit replaces it.
struct SecretField: View {
    let title: String
    @Binding var text: String
    var saved: SavedSecretAccess?
    @Environment(\.scenePhase) private var scenePhase
    @State private var typedShown = false
    @FocusState private var focused: Bool

    init(_ title: String, text: Binding<String>, saved: SavedSecretAccess? = nil) {
        self.title = title
        _text = text
        self.saved = saved
    }

    /// The saved password, while it stands in the field.
    private var standing: SavedSecretAccess? { text.isEmpty ? saved : nil }
    private var shown: Bool { standing.map { $0.value != nil } ?? typedShown }
    /// What the field holds. A saved password goes blank in the app
    /// switcher's picture.
    private var held: String {
        text.isEmpty ? (scenePhase == .active ? saved?.value ?? "" : "") : text
    }
    private var content: Binding<String> {
        Binding {
            held
        } set: { next in
            // SwiftUI also writes back what the field already holds.
            guard next != held else { return }
            if standing?.value != nil { typedShown = true }
            saved?.hide()
            text = next
        }
    }

    var body: some View {
        HStack(spacing: Theme.space6) {
            Group {
                if shown {
                    TextField(title, text: content)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.asciiCapable)
                        .privacySensitive()
                } else {
                    SecureField(title, text: content)
                }
            }
            .focused($focused)
            if let standing {
                SavedSecretButtons(saved: standing)
            } else {
                RevealButton(shown: shown, action: toggle)
            }
        }
    }

    private func toggle() {
        // Two fields take turns, so the keyboard is handed to the new one.
        let typing = focused
        typedShown.toggle()
        if typing { Task { focused = true } }
    }
}
