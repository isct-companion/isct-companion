import IsctCore
import SwiftUI

/// "Review my courses": every course the person took, by term. Each row
/// takes Recommend / Not recommended and a score in place, or opens the full
/// form; Send all sends every touched row in one go.
struct ReviewTakenScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.push) private var push
    @State private var page = ReviewPage()
    @State private var courses: [TakenCourse]?
    /// Rows with an answer, by course.
    @State private var drafts: [String: ReviewDraft] = [:]

    /// The overall question's answers, offered inline.
    @State private var verdicts: [String] = []

    private struct Term {
        let term: String
        var courses: [TakenCourse]
    }

    /// Terms in Core's order, each with its courses.
    private var terms: [Term] {
        var terms: [Term] = []
        for course in courses ?? [] {
            if let index = terms.firstIndex(where: { $0.term == course.term }) {
                terms[index].courses.append(course)
            } else {
                terms.append(Term(term: course.term, courses: [course]))
            }
        }
        return terms
    }

    var body: some View {
        List {
            Group {
                ForEach(terms, id: \.term) { term in
                    Section {
                        ForEach(term.courses, id: \.courseId) { course in
                            row(course)
                        }
                    } header: {
                        Text(verbatim: term.term)
                    }
                }
                if courses?.isEmpty == true {
                    Text(t("courseReviews.noTaken")).foregroundStyle(Theme.muted)
                }
            }
            .themedRows()
        }
        .themedList()
        .overlay { if courses == nil && page.busy { ProgressView() } }
        .navigationTitle(t("courseReviews.reviewTaken"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(t("courseReviews.submitAll")) { Task { await submitAll() } }
                    .disabled(page.busy || sendable.isEmpty)
            }
        }
        .refreshable { await load() }
        // Back from the full form, a course may now be reviewed.
        .task { await load() }
        .reviewPageFeedback(page)
    }

    private var sendable: [ReviewDraft] { Array(drafts.values) }

    @ViewBuilder
    private func row(_ course: TakenCourse) -> some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            HStack(alignment: .firstTextBaseline) {
                // The title opens what others said of the course.
                Button {
                    push(ReviewSubjectRoute(subject: course.subject, courseId: course.courseId, title: course.title))
                } label: {
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(course.title).foregroundStyle(Theme.ink)
                        if !course.teachers.isEmpty {
                            Text(ReviewLabels.teachers(course.teachers)).font(.footnote).foregroundStyle(Theme.muted)
                        }
                    }
                    .multilineTextAlignment(.leading)
                }
                .disabled(course.subject == nil)
                Spacer(minLength: Theme.space4)
                if course.reviewed {
                    // The row's "Edit review" says the same to VoiceOver.
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.ok)
                        .accessibilityHidden(true)
                }
            }
            if let subject = course.subject {
                // A review sent before is changed in the full form, which keeps its
                // other answers.
                if !course.reviewed {
                    let score = Binding {
                        drafts[course.courseId]?.score
                    } set: { score in
                        edit(course) { $0.score = score }
                    }
                    HStack(spacing: Theme.space3) {
                        ForEach(verdicts, id: \.self) { tag in
                            let chosen = drafts[course.courseId]?.tags.contains(tag) == true
                            Button {
                                edit(course) { draft in
                                    draft.tags.removeAll { verdicts.contains($0) }
                                    if !chosen { draft.tags.append(tag) }
                                }
                            } label: {
                                ReviewThumb(tag: tag, selected: chosen)
                                    .font(.title3)
                                    .foregroundStyle(chosen ? Theme.accentInk : Theme.ink)
                                    .frame(width: 52, height: 44)
                                    .background(chosen ? Theme.accent : Theme.surface2, in: Capsule())
                            }
                        }
                        ReviewScoreField(score: score)
                            .multilineTextAlignment(.trailing)
                            .frame(maxWidth: .infinity)
                    }
                    if score.wrappedValue == nil, let ownScore = course.ownScore {
                        ReviewOwnScoreButton(ownScore: ownScore, score: score)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                }
                // A link here would make the whole row open the form.
                Button(t(course.reviewed ? "courseReviews.edit" : "courseReviews.write")) {
                    push(ReviewFormRoute(subject: subject, courseId: course.courseId))
                }
                .font(.footnote)
            }
        }
        .buttonStyle(.borderless)
        .padding(.vertical, Theme.space1)
    }

    /// A row's draft starts from the one Core filled for the course; back at
    /// it, the row has nothing to send.
    private func edit(_ course: TakenCourse, _ change: (inout ReviewDraft) -> Void) {
        var draft = drafts[course.courseId] ?? course.draft
        change(&draft)
        drafts[course.courseId] = draft == course.draft ? nil : draft
    }

    private func load() async {
        if case let .taken(value, quick)? = await page.call(model, .taken) {
            courses = value
            verdicts = quick
        }
    }

    private func submitAll() async {
        if case .done? = await page.call(model, .submitQuick(drafts: sendable)) {
            drafts = [:]
            dismiss()
        }
    }
}
