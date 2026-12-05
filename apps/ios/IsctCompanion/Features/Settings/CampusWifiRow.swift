import Network
import IsctCore
import SwiftUI

struct CampusWifiRow: View {
    @Environment(AppModel.self) private var model
    @State private var busy = false

    var body: some View {
        Button {
            guard let session = model.session else { return }
            busy = true
            Task {
                defer { busy = false }
                do {
                    let wifi = NWPathMonitor(requiredInterfaceType: .wifi)
                    defer { wifi.cancel() }
                    var paths = wifi.makeAsyncIterator()
                    let interface = await paths.next()?.availableInterfaces.first { $0.type == .wifi }?.name
                    if case let .text(key) = try await session.campusWifiOnInterface(interface: interface).value() {
                        model.notices.show(t(key))
                    }
                } catch {
                    model.notices.show(AppModel.describe(error))
                }
            }
        } label: {
            Label {
                Text(t(busy ? "common.signingIn" : "tools.campusWifi.signIn")).foregroundStyle(Theme.ink)
            } icon: {
                SettingsIcon(symbol: "wifi", tint: Theme.accent)
            }
        }
        .disabled(busy || model.session == nil || model.credentials?.tokyoTech.saved != true)
    }
}
