import AppKit
import Network

// The process-wide monitor and observers are registered once by the desktop host.
private let network = NWPathMonitor()

@_cdecl("isct_watch_system_events")
public func watchSystemEvents(
    _ power: @escaping @convention(c) (Bool) -> Void,
    _ path: @escaping @convention(c) (Bool, Bool) -> Void
) {
    let center = NSWorkspace.shared.notificationCenter
    _ = center.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: nil) { _ in power(true) }
    _ = center.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: nil) { _ in power(false) }
    network.observeChanges { path($0.status == .satisfied, $0.isExpensive) }
}
