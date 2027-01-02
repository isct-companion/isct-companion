import IsctCore
import SwiftUI

/// The room of one class, for the classes Core's `ClassRoom` offers. An empty
/// room follows the school, or the weekly room.
struct ClassRoomSheet: View {
    let block: Occurrence
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var reading = CoreRead<ClassRoom>()
    @State private var room = ""
    @State private var scope = RoomScope.once
    @State private var busy = false
    @State private var failure: String?

    private var form: ClassRoom? { reading.value }

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    ReadFailure(reading)
                    if let failure { ProblemBanner(text: failure) }
                    if let form {
                        if let conflict = form.conflict {
                            Section {
                                ConflictLabel(text: roomChangedText(conflict))
                                Button(t("exam.usePublished")) { save("", .slot) }
                                Button(t("exam.keepMine")) { save(form.room, .slot) }
                            }
                        } else {
                            Section {
                                TextField(t("common.room"), text: $room)
                                if form.scopes.count > 1 {
                                    Picker(t("timetable.changeRoom"), selection: $scope) {
                                        ForEach(form.scopes, id: \.self) { value in
                                            Text(Self.label(value, form.slot)).tag(value)
                                        }
                                    }
                                    .pickerStyle(.segmented)
                                }
                            } footer: {
                                // The school's room goes into the field.
                                if let school = form.schoolRoom {
                                    Button(t("exam.sourceValue", ["value": school])) { room = school }
                                        .font(.footnote)
                                }
                            }
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .fittedSheet()
            .disabled(busy)
            .navigationTitle(t("timetable.changeRoom"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() } }
                if let form, form.conflict == nil {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("common.save")) { save(room, scope) }.disabled(busy)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .reading(reading, of: block.key) { model in
            let answer = try await model.classRoom(block.key)
            // What was typed meanwhile stays when the form is read again.
            if form == nil {
                room = answer.room
                scope = answer.scope
            }
            return answer
        }
    }
    }

    /// `每次`, `每周五 第 7–8 节`, `仅这一次`
    private static func label(_ scope: RoomScope, _ slot: RoomSlot?) -> String {
        switch (scope, slot) {
        case (.course, _): t("timetable.everyClass")
        case let (.slot, slot?):
            t("timetable.everyWeekAt", [
                "day": Format.weekdays[Int(slot.day) % 7],
                "time": Format.periods(slot.periods) ?? "\(slot.startTime)–\(slot.endTime)",
            ])
        default: t("timetable.thisLessonOnly")
        }
    }

    private func save(_ room: String, _ scope: RoomScope) {
        busy = true
        failure = nil
        Task {
            do {
                try await model.setClassRoom(block.key, room: room, scope: scope)
                dismiss()
            } catch {
                failure = AppModel.describe(error)
            }
            busy = false
        }
    }
}
