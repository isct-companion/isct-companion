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
                    let interface = await CampusWifi.interfaceName()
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
        .disabled(busy || model.session == nil)
    }
}
