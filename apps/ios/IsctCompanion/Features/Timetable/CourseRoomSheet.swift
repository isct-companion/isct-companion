import IsctCore
import SwiftUI

struct CourseRoomRequest: Identifiable {
    let courseId: String
    let title: String
    let slot: RoomSlot
    var id: String { "\(courseId)-\(slot.slot)" }
}

/// The room of one weekly class, for when the school's is wrong or late: one
/// change holds for that class all quarter.
struct CourseRoomSheet: View {
    let request: CourseRoomRequest
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var room: String
    @State private var busy = false
    @FocusState private var focused: Bool

    init(request: CourseRoomRequest) {
        self.request = request
        _room = State(initialValue: request.slot.room)
    }

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section {
                        TextField(request.slot.schoolRoom.isEmpty ? t("common.room") : request.slot.schoolRoom, text: $room)
                            .focused($focused)
                            .submitLabel(.done)
                            .onSubmit { Task { await save() } }
                            .accessibilityLabel(t("common.room"))
                        if !request.slot.schoolRoom.isEmpty, room != request.slot.schoolRoom {
                            Button(t("courses.useSchoolRoom", ["room": request.slot.schoolRoom])) { room = request.slot.schoolRoom }
                        }
                    } header: {
                        Text(request.title)
                    } footer: {
                        Text(t("timetable.roomForTheQuarter"))
                    }
                }
                .themedRows()
            }
            .themedList()
            .navigationTitle(t("timetable.changeRoom"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button(t("common.save")) { Task { await save() } }
                    }
                }
            }
        }
        .appNoticeFlow()
        .interactiveDismissDisabled(busy)
        .onAppear { focused = true }
    }

    private func save() async {
        guard !busy else { return }
        guard room != request.slot.room else { return dismiss() }
        busy = true
        defer { busy = false }
        if await model.setCourseRoom(request.courseId, request.slot, room: room) { dismiss() }
    }
}
