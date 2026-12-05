import IsctCore
import SwiftUI

struct ScreenMinute<Content: View>: View {
    @Environment(AppModel.self) private var model
    @ViewBuilder let content: (Date) -> Content
    @State private var now = AppClock.now

    var body: some View {
        content(now).task(id: model.session.map(ObjectIdentifier.init)) {
            guard let session = model.session else { return }
            now = AppClock.now
            while await session.awaitDeadline(.minute) { now = AppClock.now }
        }
    }
}

extension View {
    func onDeadline(_ at: String?, session: Session?, perform action: @escaping @MainActor () async -> Void) -> some View {
        task(id: Registration(at: at, session: session.map(ObjectIdentifier.init))) {
            guard let at, let session, await session.awaitDeadline(.at(at)) else { return }
            await action()
        }
    }
}

private struct Registration: Equatable {
    let at: String?
    let session: ObjectIdentifier?
}
