import IsctCore
import SwiftUI

/// An exam's or quiz's own date, times and room, for one of the timetable
/// exam's or of a class the person marked. Core keeps what differs from the
/// published exam (`editExam`). Linking an exam to a course stays on desktop.
struct ExamSheet: View {
    let block: Occurrence
    var saved: () -> Void = {}
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var exam: ExamView?
    @State private var date = AppClock.now
    @State private var start = AppClock.now
    @State private var end = AppClock.now
    @State private var room = ""
    @State private var busy = false

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    if let exam {
                        if let conflict = exam.conflict {
                            if conflict.removed {
                                Text(t("exam.noLongerInThePublished"))
                            } else {
                                ConflictChoice(
                                    label: t("exam.thePublishedTimetableChangedAfter"),
                                    mine: Self.facts(exam.date, exam.startTime, exam.endTime, exam.room),
                                    published: Self.facts(
                                        exam.source.date, exam.source.startTime, exam.source.endTime, exam.source.room),
                                    onKeep: { save(exam.date, exam.startTime, exam.endTime, exam.room) },
                                    onFollow: { save(nil, nil, nil, nil) })
                            }
                        }
                        Section {
                            DatePicker(t("common.date"), selection: $date, displayedComponents: .date)
                            DatePicker(t("common.startTime"), selection: $start, displayedComponents: .hourAndMinute)
                            DatePicker(t("common.endTime"), selection: $end, displayedComponents: .hourAndMinute)
                            LabeledContent(t("common.room")) {
                                TextField(t("common.room"), text: $room).multilineTextAlignment(.trailing)
                            }
                        } footer: {
                            if exam.edited {
                                Text(t("exam.sourceValue", ["value": Self.facts(
                                    exam.source.date, exam.source.startTime, exam.source.endTime, exam.source.room)]))
                            }
                        }
                        // School times are Tokyo times wherever the phone is.
                        .environment(\.timeZone, .tokyo)
                        if exam.edited {
                            Button(t("exam.resetToSource")) { save(nil, nil, nil, nil) }
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .fittedSheet()
            .disabled(busy)
            .navigationTitle(t("exam.editExam"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) {
                        save(AppModel.civil(date), Format.clockTime(start), Format.clockTime(end), room)
                    }
                    .disabled(busy || exam == nil)
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .appNoticeFlow()
        .task {
            guard let answer = await model.exam(block) else { return dismiss() }
            date = Format.civilDate(answer.date) ?? date
            start = Format.timeToday(answer.startTime ?? block.startTime) ?? start
            end = Format.timeToday(answer.endTime ?? block.endTime) ?? end
            room = answer.room
            exam = answer
        }
    }

    private static func facts(_ date: String, _ start: String?, _ end: String?, _ room: String) -> String {
        let time = [start, end].compactMap { $0 }.joined(separator: "–")
        return [Format.shownDate(date), time, room].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// Nothing given follows the published exam, or the class, again.
    private func save(_ date: String?, _ start: String?, _ end: String?, _ room: String?) {
        guard !busy else { return }
        busy = true
        Task {
            if await model.editExam(block.key, date: date, startTime: start, endTime: end, room: room) {
                dismiss()
                saved()
            }
            busy = false
        }
    }
}
