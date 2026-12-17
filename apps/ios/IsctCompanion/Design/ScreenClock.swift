import SwiftUI

/// Refresh a visible view when its Core read model says the display changes.
private struct ScreenDeadline: ViewModifier {
    @Environment(\.scenePhase) private var scene
    let at: String?
    let action: @MainActor () async -> Void

    func body(content: Content) -> some View {
        let deadline = scene == .active ? Format.date(at) : nil
        content.task(id: deadline) {
            guard let deadline else { return }
            do {
                try await Task.sleep(for: .seconds(max(0, AppClock.until(deadline))))
            } catch { return }
            await action()
        }
    }
}

extension View {
    func onDeadline(_ at: String?, perform action: @escaping @MainActor () async -> Void) -> some View {
        modifier(ScreenDeadline(at: at, action: action))
    }
}
