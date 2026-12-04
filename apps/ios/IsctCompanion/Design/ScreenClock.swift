import SwiftUI

/// The shell's one screen clock. Views that show time register what they
/// wait for while they are on screen: each minute (`ScreenMinute`), or an
/// instant Core gave (`onScreenClock(reaching:perform:)`: a label's
/// `nextChangeAt`, the Today view's `nextBoundary`). One task sleeps until
/// the nearest minute boundary or registered instant, then advances `now`,
/// and the views whose wait came due run. Nothing sleeps while no view is
/// registered or the scene is not active. Times are on `AppClock`, so the
/// demo's offset clock turns its minutes on time too. Text SwiftUI keeps
/// current by itself (`Text(timerInterval:)`) needs no clock.
@MainActor @Observable
final class ScreenClock {
    static let shared = ScreenClock()

    /// The last tick, on `AppClock`.
    private(set) var now = AppClock.now
    /// What each registered view waits for; nil waits for minutes only.
    @ObservationIgnored private var waits: [UUID: Date?] = [:]
    @ObservationIgnored private var active = true
    @ObservationIgnored private var sleeper: Task<Void, Never>?

    /// `view` waits for `instant` (or only for minutes) from now on. A clock
    /// that was idle, or an instant already past, catches `now` up at once.
    func watch(_ view: UUID, until instant: Date?) {
        waits[view] = .some(instant)
        let current = AppClock.now
        if sleeper == nil || instant.map({ $0 > now && $0 <= current }) == true { now = current }
        arm()
    }

    func unwatch(_ view: UUID) {
        waits.removeValue(forKey: view)
        arm()
    }

    /// The scene became active or left it; on return the clock catches up,
    /// so a wait that ran out meanwhile runs now.
    func scene(active: Bool) {
        self.active = active
        if active { now = AppClock.now }
        arm()
    }

    private func arm() {
        sleeper?.cancel()
        sleeper = nil
        guard active, !waits.isEmpty else { return }
        let current = AppClock.now
        let minute = Date(timeIntervalSinceReferenceDate: ((current.timeIntervalSinceReferenceDate / 60).rounded(.down) + 1) * 60)
        let next = waits.values.compactMap { $0 }.filter { $0 > current && $0 < minute }.min() ?? minute
        sleeper = Task { [weak self] in
            try? await Task.sleep(for: .seconds(next.timeIntervalSince(current)))
            guard !Task.isCancelled, let self else { return }
            now = max(AppClock.now, next)
            arm()
        }
    }
}

/// Content that redraws with the screen clock's minutes while it is shown.
struct ScreenMinute<Content: View>: View {
    @ViewBuilder let content: (Date) -> Content
    @State private var id = UUID()

    var body: some View {
        content(ScreenClock.shared.now)
            .onAppear { ScreenClock.shared.watch(id, until: nil) }
            .onDisappear { ScreenClock.shared.unwatch(id) }
    }
}

extension View {
    /// Runs `action` when `AppClock` reaches `instant`, a time Core gave,
    /// while the view is shown and the scene active, or as soon as it is
    /// active again if the instant passed meanwhile. Until `instant` changes,
    /// every later tick of the clock runs it again, so a read that failed is
    /// tried once more.
    func onScreenClock(reaching instant: Date?, perform action: @escaping @MainActor () async -> Void) -> some View {
        modifier(ScreenClockWake(instant: instant, action: action))
    }
}

private struct ScreenClockWake: ViewModifier {
    let instant: Date?
    let action: @MainActor () async -> Void
    @State private var id = UUID()

    func body(content: Content) -> some View {
        let clock = ScreenClock.shared
        content
            .onAppear { watch() }
            .onChange(of: instant) { watch() }
            .onDisappear { clock.unwatch(id) }
            .task(id: instant.map { [$0, clock.now] }) {
                if let instant, clock.now >= instant { await action() }
            }
    }

    private func watch() {
        if let instant { ScreenClock.shared.watch(id, until: instant) } else { ScreenClock.shared.unwatch(id) }
    }
}
