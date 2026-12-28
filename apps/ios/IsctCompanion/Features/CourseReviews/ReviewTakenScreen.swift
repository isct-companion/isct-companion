import IsctCore
import SwiftUI

/// "Review my courses": the courses the person took in a quarter. Each row
/// takes Recommend / Not recommended and a score in place, or opens the full
/// form; Send all sends every touched row of any quarter in one go.
struct ReviewTakenScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.push) private var push
    @State private var page = ReviewPage()
    @State private var courses: [TakenCourse]?
    @State private var term: String?
    /// Rows with an answer, by course.
    @State private var drafts: [String: ReviewDraft] = [:]

    /// The overall question's answers, offered inline.
    @State private var verdicts: [String] = []
    @State private var needsIdentity = false

    var body: some View {
        List {
            Group {
                if needsIdentity {
                    NeedIdentityNotice()
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                }
                if let courses, !courses.isEmpty {
                    Section {
                        TermPicker(term: term, terms: courses.map(\.term)) { term = $0 }
                    }
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
                }
                let shown = (courses ?? []).filter { $0.term == term }
                Section {
                    ForEach(shown, id: \.courseId) { row($0) }
                }
                if courses != nil && shown.isEmpty {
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
                Button(sendTitle) { Task { await submitAll() } }
                    .disabled(page.busy || sendable.isEmpty)
            }
        }
        .refreshable { await load() }
        // Back from the full form, a course may now be reviewed.
        .task { await load() }
        .reviewPageFeedback(page)
    }

    private var sendable: [ReviewDraft] { Array(drafts.values) }

    /// Rows of other quarters go too, so it says how many.
    private var sendTitle: String {
        t("courseReviews.submitAll") + (drafts.isEmpty ? "" : " (\(drafts.count))")
    }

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
                if course.quick && !needsIdentity {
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
                .disabled(needsIdentity)
            }
        }
        .buttonStyle(.borderless)
        // An answer given while the others are sent would go unsent.
        .disabled(page.busy)
        .padding(.vertical, Theme.space1)
    }

    /// A row's draft starts from the one Core filled for the course; back at
    /// it, the row has nothing to send.
    private func edit(_ course: TakenCourse, _ change: (inout ReviewDraft) -> Void) {
        var draft = drafts[course.courseId] ?? course.draft
        change(&draft)
        drafts[course.courseId] = draft == course.draft ? nil : draft
    }

    private func load(keepsProblem: Bool = false) async {
        if case let .taken(first, value, quick, needs)? = await page.call(model, .taken, keepsProblem: keepsProblem) {
            courses = value
            // Reviewed meanwhile, a row has nothing to send.
            let open = Set(value.filter(\.quick).map(\.courseId))
            drafts = drafts.filter { open.contains($0.key) }
            term = term ?? first
            verdicts = quick
            needsIdentity = needs
        }
    }

    private func submitAll() async {
        if case .done? = await page.call(model, .submitQuick(drafts: sendable)) {
            drafts = [:]
            model.notices.show(t("courseReviews.submitted"))
            dismiss()
        } else {
            // One was refused; the others went, and their rows are read again.
            await load(keepsProblem: true)
        }
    }
}
