import SwiftUI

/// The shell's one screen clock: a `TimelineView` on it redraws at the start
/// of each minute and at the Core-given instants it is handed (a label's
/// `nextChangeAt`, the Today view's `nextBoundary`), and SwiftUI runs it only
/// while it shows the view. Minutes are counted on `AppClock`, so the demo's
/// offset clock turns its minutes on time too. Text SwiftUI keeps current by
/// itself (`Text(timerInterval:)`) needs no clock; a label Core words waits
/// for Core's next instant through `onScreenClock(reaching:perform:)`.
struct ScreenClock: TimelineSchedule {
    /// Instants on `AppClock` to wake at besides the minutes.
    var wakes: [Date] = []

    /// The start, then each minute boundary and wake after it in order, on
    /// the system clock `TimelineView` runs on.
    func entries(from start: Date, mode: TimelineScheduleMode) -> some Sequence<Date> {
        let wakes = wakes.map(AppClock.system).filter { $0 > start }.sorted()
        // Whole minutes are counted, not rounded from the last entry, so a
        // boundary never repeats.
        let minute = (AppClock.at(start).timeIntervalSinceReferenceDate / 60).rounded(.down)
        return sequence(state: (wakes: wakes[...], minute: minute, started: false)) { state -> Date? in
            guard state.started else {
                state.started = true
                return start
            }
            let boundary = AppClock.system(Date(timeIntervalSinceReferenceDate: (state.minute + 1) * 60))
            if let wake = state.wakes.first, wake < boundary { return state.wakes.removeFirst() }
            state.minute += 1
            return boundary
        }
    }
}

extension View {
    /// Runs `action` when `AppClock` reaches `instant`, a time Core gave,
    /// while the scene is active, or as soon as it is active again if the
    /// instant passed meanwhile. Until `instant` changes, every later tick of
    /// the clock runs it again, so a read that failed is tried once more.
    func onScreenClock(reaching instant: Date?, perform action: @escaping @MainActor () async -> Void) -> some View {
        modifier(ScreenClockWake(instant: instant, action: action))
    }
}

private struct ScreenClockWake: ViewModifier {
    let instant: Date?
    let action: @MainActor () async -> Void
    @Environment(\.scenePhase) private var scene

    func body(content: Content) -> some View {
        content.background {
            if let instant, scene == .active {
                TimelineView(ScreenClock(wakes: [instant])) { context in
                    Color.clear.task(id: context.date) {
                        if context.date >= AppClock.system(instant) { await action() }
                    }
                }
                // A new instant starts a new timeline, whose first entry
                // catches an instant already past.
                .id(instant)
            }
        }
    }
}
