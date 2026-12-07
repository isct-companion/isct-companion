import SwiftUI

struct MapSection: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Section(t("settings.main.map")) {
            Picker(selection: Binding(
                get: { model.preferences?.campusMapRoomView ?? "flat" },
                set: { value in Task { await model.setPreference(.campusMapRoomView(value: value)) } }
            )) {
                Text(t("settings.main.roomFlatMap")).tag("flat")
                Text(t("settings.main.roomBuildingOverview")).tag("overview")
            } label: {
                Label { Text(t("settings.main.roomsOpenIn")) } icon: { SettingsIcon(symbol: "square.3.layers.3d", tint: Theme.accent) }
            }
            Picker(selection: Binding(
                get: { model.preferences?.mapsApp ?? "apple" },
                set: { value in Task { await model.setPreference(.mapsApp(value: value)) } }
            )) {
                Text(t("settings.main.appleMaps")).tag("apple")
                Text(t("settings.main.googleMaps")).tag("google")
            } label: {
                Label { Text(t("settings.main.openPlacesIn")) } icon: { SettingsIcon(symbol: "map", tint: Theme.ok) }
            }
        }
    }
}
