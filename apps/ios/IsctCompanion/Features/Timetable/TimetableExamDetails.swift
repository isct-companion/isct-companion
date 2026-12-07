import IsctCore
import SwiftUI

/// A snapshot of the tapped session, including past weeks.
struct TimetableExamSelection: Identifiable {
    let block: Occurrence

    var id: String { block.key }
    var kind: String { t(block.quiz == true ? "common.quiz" : "common.exam") }
    var time: String { "\(block.startTime)–\(block.endTime)" }
    var roomNote: String? {
        block.usualRoom.map { t("timetable.notTheUsualRoom", ["room": $0]) }
    }
    var sourceNote: String? {
        block.sourceChanged == true ? t("common.timetableChanged") : nil
    }
    var accessibilityText: String {
        [kind, block.title, Format.dayTitle(block.date), time, block.room, roomNote, sourceNote]
            .compactMap { $0 }
            .filter { !$0.isEmpty }
            .joined(separator: ", ")
    }
}

struct TimetableExamDetails: View {
    let selection: TimetableExamSelection
    let openCourse: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section {
                        Text(selection.block.title).font(.headline)
                        Text("\(Format.dayTitle(selection.block.date)) · \(selection.time)")
                            .monospacedDigit()
                        if !selection.block.room.isEmpty {
                            LabeledContent(t("common.room")) {
                                Text(selection.block.room).multilineTextAlignment(.trailing)
                            }
                        }
                        if let note = selection.roomNote {
                            Text(note).foregroundStyle(Theme.warn)
                        }
                        if let note = selection.sourceNote {
                            Text(note).foregroundStyle(Theme.warn)
                        }
                    }
                    if let id = selection.block.courseId {
                        Button(t("common.openCourse")) { openCourse(id) }
                    }
                }
                .themedRows()
            }
            .themedList()
            .navigationTitle(selection.kind)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.done")) { dismiss() }
                }
            }
        }
        .appNoticeFlow()
    }
}
