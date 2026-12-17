import IsctCore
import SwiftUI

/// The room of one class, every week or this once, as Core's `ClassRoom` has
/// it. An empty room follows the school, or the weekly room.
struct ClassRoomSheet: View {
    let block: Occurrence
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var form: ClassRoom?
    @State private var room = ""
    @State private var once = false
    @State private var busy = false

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    if let form {
                        if let conflict = form.conflict {
                            Section {
                                ConflictLabel(text: roomChangedText(conflict))
                                Button(t("exam.usePublished")) { save("", everyWeek: true) }
                                Button(t("exam.keepMine")) { save(form.room, everyWeek: true) }
                            }
                        } else {
                            Section {
                                TextField(t("common.room"), text: $room)
                                if form.everyWeek {
                                    Picker(t("timetable.changeRoom"), selection: $once) {
                                        Text(t("timetable.everyWeek")).tag(false)
                                        Text(t("timetable.thisLessonOnly")).tag(true)
                                    }
                                    .pickerStyle(.segmented)
                                }
                            } footer: {
                                if let school = form.schoolRoom { Text(t("exam.sourceValue", ["value": school])) }
                            }
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .disabled(busy)
            .navigationTitle(t("timetable.changeRoom"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() } }
                if let form, form.conflict == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("common.save")) { save(room, everyWeek: !once) }.disabled(busy)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .presentationDetents([.medium])
        .task {
            guard let answer = await model.classRoom(block.key) else { return dismiss() }
            room = answer.room
            once = answer.once
            form = answer
        }
    }

    private func save(_ room: String, everyWeek: Bool) {
        busy = true
        Task {
            if await model.setClassRoom(block.key, room: room, everyWeek: everyWeek) { dismiss() }
            busy = false
        }
    }
}
