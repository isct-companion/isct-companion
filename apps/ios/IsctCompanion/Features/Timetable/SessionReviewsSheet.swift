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
                    SessionReviewForm(review: root).id(root.id)
                } else {
                    list
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.close")) { dismiss() } }
            }
            .navigationDestination(for: String.self) { id in
                if let review = model.sessionReviews.first(where: { $0.id == id }) {
                    SessionReviewForm(review: review)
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
    @Environment(AppModel.self) private var model
    @State private var busy = false
    @State private var note: String?
    @State private var confirmsDiscard = false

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
                            onKeep: { try await decide(.keep(field: row.field)) },
                            onFollow: { try await decide(.follow(field: row.field)) })
                    }
                } else {
                    if !candidates.isEmpty {
                        Section(t("sessionReview.whichClass")) {
                            ForEach(candidates, id: \.self) { lesson in
                                Button { run(.attach(date: lesson.date, startTime: lesson.startTime, endTime: lesson.endTime)) } label: {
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
                            Button(t("sessionReview.keepAsOwn")) { run(.personal) }
                        }
                        Button(t("sessionReview.discard"), role: .destructive) { confirmsDiscard = true }
                            .confirmationDialog(
                                t("sessionReview.discardTitle"), isPresented: $confirmsDiscard, titleVisibility: .visible
                            ) {
                                Button(t("sessionReview.discard"), role: .destructive) { run(.discard) }
                            } message: {
                                Text(t("sessionReview.discardBody", ["value": review.changed.text]))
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

    private var candidates: [ReviewLesson] {
        review.candidates.filter { $0 == review.suggested } + review.candidates.filter { $0 != review.suggested }
    }

    private func run(_ decision: SessionDecision) {
        guard !busy else { return }
        busy = true
        Task {
            do { try await decide(decision) } catch { note = AppModel.describe(error) }
            busy = false
        }
    }

    /// A refused decision was made on a review that changed since it was
    /// shown: the model has read it again, and the person is asked again.
    private func decide(_ decision: SessionDecision) async throws {
        note = nil
        if try await !model.decideSession(review, decision) { note = t("sessionReview.changed") }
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
        guard let value, !value.isEmpty else { return t("sessionReview.none") }
        guard self == .mark else { return value }
        let marks: [String: SessionMark] = ["class": .class, "exam": .exam, "quiz": .quiz, "cancelled": .cancelled]
        return marks[value]?.label ?? value
    }
}
