import Network
import NetworkExtension
import IsctCore
import SwiftUI

struct CampusWifiRow: View {
    @Environment(AppModel.self) private var model
    @State private var busy = false
    /// The copy key of the stage Core reports while a sign-in runs.
    @State private var stage: String?

    var body: some View {
        Button {
            guard let session = model.session else { return }
            busy = true
            Task {
                defer { busy = false; stage = nil }
                do {
                    let interface = await wifiInterface(within: .zero)
                    let progress = WifiProgress { key in Task { @MainActor in stage = key } }
                    if case let .campusWifi(outcome) = try await session.campusWifiOnInterface(interface: interface, join: HotspotJoin(), progress: progress).value() {
                        model.notices.show(t(campusWifiCopyKey(outcome: outcome)))
                    }
                } catch let error as SdkError where error.code == .cancelled {
                    // Declining the system's prompt is no failure to report.
                } catch {
                    model.notices.show(AppModel.describe(error))
                }
            }
        } label: {
            Label {
                Text(t(busy ? stage ?? "common.signingIn" : "tools.campusWifi.signIn")).foregroundStyle(Theme.ink)
            } icon: {
                SettingsIcon(symbol: "wifi", tint: Theme.accent)
            }
        }
        .disabled(busy || model.session == nil || model.credentials?.tokyoTech.saved != true)
    }
}

/// Hands each stage Core reports to the row.
private final class WifiProgress: NativeWifiProgress, Sendable {
    private let report: @Sendable (String) -> Void
    init(_ report: @escaping @Sendable (String) -> Void) { self.report = report }
    func show(copyKey: String) { report(copyKey) }
}

/// Core asks this to join ScienceTokyo when the phone is on another Wi-Fi or
/// none. The system asks the person once, then keeps the network.
private final class HotspotJoin: NativeWifiJoin, Sendable {
    func join(ssid: String, passphrase: String) async throws -> String {
        do {
            try await NEHotspotConfigurationManager.shared.apply(NEHotspotConfiguration(ssid: ssid, passphrase: passphrase, isWEP: false))
        } catch let error as NSError where error.domain == NEHotspotConfigurationErrorDomain
            && error.code == NEHotspotConfigurationError.alreadyAssociated.rawValue {
        } catch let error as NSError where error.domain == NEHotspotConfigurationErrorDomain
            && error.code == NEHotspotConfigurationError.userDenied.rawValue {
            throw SdkError(.cancelled, "The person declined to join \(ssid).")
        } catch {
            throw SdkError(.wifiJoinFailed, error.localizedDescription)
        }
        guard let interface = await wifiInterface(within: .seconds(15)) else {
            throw SdkError(.wifiJoinFailed, "No Wi-Fi interface after joining.")
        }
        return interface
    }
}

/// The physical Wi-Fi interface (`en0`) once it carries a path, waiting up to
/// `limit` for one to appear.
private func wifiInterface(within limit: Duration) async -> String? {
    let deadline = ContinuousClock.now + limit
    while true {
        let monitor = NWPathMonitor(requiredInterfaceType: .wifi)
        var paths = monitor.makeAsyncIterator()
        let name = await paths.next()?.availableInterfaces.first { $0.type == .wifi }?.name
        monitor.cancel()
        if name != nil || ContinuousClock.now >= deadline { return name }
        try? await Task.sleep(for: .milliseconds(500))
    }
}
