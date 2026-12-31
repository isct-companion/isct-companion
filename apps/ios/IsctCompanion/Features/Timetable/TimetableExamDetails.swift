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
        [kind, block.title, Format.dayTitle(block.date), time, block.roomLabel, block.roomPlace, roomNote, sourceNote]
            .compactMap { $0 }
            .filter { !$0.isEmpty }
            .joined(separator: ", ")
    }
}

struct TimetableExamDetails: View {
    let selection: TimetableExamSelection
    let openCourse: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var review: SessionReviewRequest?
    @State private var editsExam = false

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section {
                        Text(selection.block.title).font(.headline)
                        Text("\(Format.dayTitle(selection.block.date)) · \(selection.time)")
                            .monospacedDigit()
                        if !selection.block.roomLabel.isEmpty {
                            LabeledContent(t("common.room")) {
                                Text(selection.block.roomLabel).multilineTextAlignment(.trailing)
                            }
                        }
                        if let place = selection.block.roomPlace {
                            Text(place).font(.footnote).foregroundStyle(Theme.muted)
                        }
                        if let note = selection.roomNote {
                            Text(note).foregroundStyle(Theme.warn)
                        }
                        if let note = selection.sourceNote {
                            Text(note).foregroundStyle(Theme.warn)
                        }
                    }
                    if let id = selection.block.review {
                        Button(t("sessionReview.open")) { review = .init(id: id) }
                    }
                    if selection.block.takesExamForm {
                        Button(t("exam.editExam")) { editsExam = true }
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
        // The details are of the block as it was tapped: once its change is
        // settled they no longer hold.
        .sheet(item: $review, onDismiss: {
            if !model.sessionReviews.contains(where: { $0.id == selection.block.review }) { dismiss() }
        }) { SessionReviewsSheet(opened: $0.id) }
        // Once saved, the tapped block's details no longer hold.
        .sheet(isPresented: $editsExam) { ExamSheet(block: selection.block) { dismiss() } }
        .appNoticeFlow()
    }
}
