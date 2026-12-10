import AppKit
import Network

private let network = NWPathMonitor()

@_cdecl("isct_watch_system_events")
public func watchSystemEvents(
    _ power: @escaping @convention(c) (Bool) -> Void,
    _ path: @escaping @convention(c) (Bool, Bool) -> Void,
    _ clock: @escaping @convention(c) () -> Void
) {
    let center = NSWorkspace.shared.notificationCenter
    _ = center.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: nil) { _ in power(true) }
    _ = center.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: nil) { _ in power(false) }
    network.observeChanges { path($0.status == .satisfied, $0.isExpensive) }
    // Someone set the clock, or it synced: a wall-clock deadline moved.
    _ = NotificationCenter.default.addObserver(forName: .NSSystemClockDidChange, object: nil, queue: nil) { _ in clock() }
}
