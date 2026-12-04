import IsctCore
import SwiftUI

extension Session {
    /// A view disappearing cancels its registration even while Core is suspended.
    func waitForScreen(_ time: ScreenTime) async -> Bool {
        guard !Task.isCancelled, let wait = try? screenWait(time: time) else { return false }
        return await withTaskCancellationHandler {
            let reached = await wait.reached()
            return reached && !Task.isCancelled
        } onCancel: { wait.cancel() }
    }
}

struct ScreenMinute<Content: View>: View {
    @Environment(AppModel.self) private var model
    @ViewBuilder let content: (Date) -> Content
    @State private var now = AppClock.now

    var body: some View {
        content(now).task(id: model.session.map(ObjectIdentifier.init)) {
            guard let session = model.session else { return }
            now = AppClock.now
            while await session.waitForScreen(.minute) { now = AppClock.now }
        }
    }
}

extension View {
    func onScreenClock(reaching instant: Date?, perform action: @escaping @MainActor () async -> Void) -> some View {
        modifier(ScreenWake(instant: instant, action: action))
    }
}

private struct ScreenWake: ViewModifier {
    @Environment(AppModel.self) private var model
    let instant: Date?
    let action: @MainActor () async -> Void

    func body(content: Content) -> some View {
        content.task(id: Registration(instant: instant, session: model.session.map(ObjectIdentifier.init))) {
            guard let instant, let session = model.session else { return }
            let millis = Int64((instant.timeIntervalSince1970 * 1000).rounded())
            if await session.waitForScreen(.at(millis: millis)) { await action() }
        }
    }

    private struct Registration: Equatable {
        let instant: Date?
        let session: ObjectIdentifier?
    }
}
