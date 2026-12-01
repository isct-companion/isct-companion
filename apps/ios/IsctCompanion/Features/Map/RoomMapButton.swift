import SwiftUI

/// Browse is always available. A course shortcut appears once Core can place it.
struct RoomMapButton<Content: View>: View {
    let room: String?
    @ViewBuilder var label: Content
    @Environment(AppModel.self) private var model
    @Environment(\.openCampusMap) private var openCampusMap
    @State private var placed = false

    var body: some View {
        // A ZStack, not a Group: an empty Group would never run its task.
        ZStack {
            if room == nil || placed {
                Button {
                    openCampusMap(room)
                } label: {
                    label
                }
                .buttonStyle(PressableStyle())
                .accessibilityLabel(t(room == nil ? "campusMap.browse" : "campusMap.open"))
            }
        }
        // Again once the map's file lands (the reference source's update)
        // or the data changes.
        .task(id: "\(room ?? "")|\(model.contentRevision)|\(model.syncSource("references")?.lastUpdated ?? "")") {
            guard let room else { return }
            let known = await model.campusMapHas(room)
            guard !Task.isCancelled else { return }
            placed = known
        }
    }
}
