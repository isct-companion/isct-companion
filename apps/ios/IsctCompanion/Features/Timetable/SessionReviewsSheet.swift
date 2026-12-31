import IsctCore
import SwiftUI

/// The review a timetable block or an exam's details opens.
struct SessionReviewRequest: Identifiable {
    let id: String
}

/// 今日's line while class changes wait for the person; it leaves with the
/// last of them, so it has no close button.
struct SessionReviewNotice: View {
    let count: Int
    @State private var open = false

    var body: some View {
        NoticeBanner(background: Theme.warnSoft) {
            HStack(spacing: Theme.space5) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(Theme.warn)
                    .accessibilityHidden(true)
                Text(t("sessionReview.waiting", ["count": count]))
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button(t("sessionReview.open")) { open = true }
                    .font(.subheadline.weight(.semibold))
                    .buttonStyle(.borderless)
            }
            .foregroundStyle(Theme.ink)
        }
        .sheet(isPresented: $open) { SessionReviewsSheet() }
    }
}

/// The class changes that wait (Core's `SessionReviews`), and the one chosen.
/// With `opened` it shows that one alone and closes once it is settled.
struct SessionReviewsSheet: View {
    var opened: String?
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var path: [String] = []
    @State private var busy = false

    /// The review the sheet opens on; none shows the list.
    private var root: SessionReview? {
        if let opened { return model.sessionReviews.first { $0.id == opened } }
        return path.isEmpty && model.sessionReviews.count == 1 ? model.sessionReviews.first : nil
    }

    private var finished: Bool {
        opened == nil ? model.sessionReviews.isEmpty : root == nil
    }

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let root {
                    SessionReviewForm(review: root, busy: $busy).id(root.id)
                } else {
                    list
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.close")) { dismiss() }.disabled(busy) }
            }
            .navigationDestination(for: String.self) { id in
                if let review = model.sessionReviews.first(where: { $0.id == id }) {
                    SessionReviewForm(review: review, busy: $busy)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onChange(of: finished, initial: true) { _, finished in
            if finished { dismiss() }
        }
        .onChange(of: model.sessionReviews.map(\.id)) { _, waiting in
            path.removeAll { !waiting.contains($0) }
        }
        .appNoticeFlow()
    }

    private var list: some View {
        Form {
            ForEach(model.sessionReviews, id: \.id) { review in
                NavigationLink(value: review.id) {
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(review.title)
                        Text(review.changed.text).font(.footnote).foregroundStyle(Theme.muted)
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("sessionReview.title"))
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// One change that waits, and the decisions Core takes on it. None is chosen
/// for the person; the nearest class only comes first.
private struct SessionReviewForm: View {
    let review: SessionReview
    /// While a choice is being saved the sheet stays open.
    @Binding var busy: Bool
    @Environment(AppModel.self) private var model
    @State private var note: String?
    /// The review as it was when the person asked to discard it.
    @State private var discarding: SessionReview?

    var body: some View {
        Form {
            Group {
                Section {
                    ConflictLabel(text: issue)
                    if review.issue == .fields {
                        Text(review.changed.text)
                    } else {
                        Text(t("exam.yourEditValue", ["value": review.changed.text]))
                        if let current = review.current {
                            Text(t("sessionReview.now", ["value": current.text]))
                        }
                    }
                    if let note { Text(note).foregroundStyle(Theme.danger) }
                }
                if review.issue == .fields {
                    ForEach(review.fields, id: \.field) { row in
                        ConflictChoice(
                            label: row.field.label, mine: row.field.text(row.mine), published: row.field.text(row.current),
                            onKeep: { decide(.keep(field: row.field)) },
                            onFollow: { decide(.follow(field: row.field)) })
                    }
                } else {
                    if !review.candidates.isEmpty {
                        Section(t("sessionReview.whichClass")) {
                            ForEach(review.candidates, id: \.self) { lesson in
                                Button { decide(.attach(date: lesson.date, startTime: lesson.startTime, endTime: lesson.endTime)) } label: {
                                    HStack {
                                        Text(lesson.text)
                                        if lesson == review.suggested {
                                            Spacer()
                                            Tag(text: t("sessionReview.nearest"))
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Section {
                        if review.canKeepAsOwn {
                            Button(t("sessionReview.keepAsOwn")) { decide(.personal) }
                        }
                        Button(t("sessionReview.discard"), role: .destructive) { discarding = review }
                            .confirmationDialog(
                                t("sessionReview.discardTitle"),
                                isPresented: Binding(get: { discarding != nil }, set: { if !$0 { discarding = nil } }),
                                titleVisibility: .visible, presenting: discarding
                            ) { asked in
                                Button(t("sessionReview.discard"), role: .destructive) { decide(.discard, on: asked) }
                            } message: { asked in
                                Text(t("sessionReview.discardBody", ["value": asked.changed.text]))
                            }
                    }
                }
            }
            .themedRows()
            .disabled(busy)
        }
        .themedList()
        .navigationTitle(review.title)
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(busy)
        .interactiveDismissDisabled(busy)
    }

    private var issue: String {
        switch review.issue {
        case .fields: t("sessionReview.fields")
        case .missing: t("sessionReview.missing")
        case .occupied: t("sessionReview.occupied")
        case .ambiguous: t("sessionReview.ambiguous")
        }
    }

    /// A refused decision was made on a review that changed since it was
    /// shown: the model has read it again, and the person is asked again.
    private func decide(_ decision: SessionDecision, on asked: SessionReview? = nil) {
        guard !busy else { return }
        busy = true
        note = nil
        Task {
            do {
                if try await !model.decideSession(asked ?? review, decision) { note = t("sessionReview.changed") }
            } catch { note = AppModel.describe(error) }
            busy = false
        }
    }
}

extension ReviewLesson {
    /// `2026/11/25 (水) 08:50–10:30 · M-B104 · 試験`
    var text: String {
        ["\(Format.dayTitle(date)) \(startTime)–\(endTime)", room, mark == .class ? nil : mark.label]
            .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

private extension SessionMark {
    var label: String {
        switch self {
        case .class: t("sessionReview.class")
        case .exam: t("common.exam")
        case .quiz: t("common.quiz")
        case .cancelled: t("common.noClass")
        }
    }
}

private extension SessionField {
    var label: String {
        switch self {
        case .when: t("sessionReview.time")
        case .room: t("common.room")
        case .mark: t("sessionReview.kind")
        case .title: t("courses.title")
        case .exam: t("common.exam")
        }
    }

    /// A field's value as shown; Core names a mark by its code.
    func text(_ value: String?) -> String {
        guard let value, !value.isEmpty else { return t("courses.none") }
        guard self == .mark else { return value }
        let marks: [String: SessionMark] = ["class": .class, "exam": .exam, "quiz": .quiz, "cancelled": .cancelled]
        return marks[value]?.label ?? value
    }
}
