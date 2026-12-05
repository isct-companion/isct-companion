import SwiftUI

/// Settings → Map: how a room picked by name opens (the flat floor or the
/// building overview; Core applies it), and which maps app the campus
/// map's "Open in Maps" links open in. Core builds the link from this
/// device setting.
struct MapSection: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Section(t("settings.main.map")) {
            Picker(selection: Binding(
                get: { model.records.settings.text("campusMapRoomView") ?? "flat" },
                set: { value in Task { await model.updateSettings { $0["campusMapRoomView"] = value } } }
            )) {
                Text(t("settings.main.roomFlatMap")).tag("flat")
                Text(t("settings.main.roomBuildingOverview")).tag("overview")
            } label: {
                Label { Text(t("settings.main.roomsOpenIn")) } icon: { SettingsIcon(symbol: "square.3.layers.3d", tint: Theme.accent) }
            }
            Picker(selection: Binding(
                get: { model.records.settings.text("mapsApp") ?? "apple" },
                set: { value in Task { await model.updateSettings { $0["mapsApp"] = value } } }
            )) {
                Text(t("settings.main.appleMaps")).tag("apple")
                Text(t("settings.main.googleMaps")).tag("google")
            } label: {
                Label { Text(t("settings.main.openPlacesIn")) } icon: { SettingsIcon(symbol: "map", tint: Theme.ok) }
            }
        }
    }
}
