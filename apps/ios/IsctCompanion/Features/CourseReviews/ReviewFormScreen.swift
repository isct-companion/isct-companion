import IsctCore
import SwiftUI

/// The review form for one subject. Core says after every change what is
/// asked now, how long the text is and whether the draft can be sent.
struct ReviewFormScreen: View {
    let route: ReviewFormRoute
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var page = ReviewPage()
    @State private var editing: Editing?
    @State private var failed = false
    @State private var acceptTerms = false
    /// The app was left with an earlier review open: it shows again once the
    /// device check passed, with what was changed in it.
    @State private var locked = false
    /// Counts the times the app was left: an answer from before one shows nothing.
    @State private var hidings = 0
    @Environment(\.scenePhase) private var scenePhase

    /// The form with Core's latest check, and the draft as the author has it.
    private struct Editing {
        var form: ReviewForm
        var draft: ReviewDraft
        var progress: ReviewProgress
        /// The year Core filled in, the one that can be stated.
        let year: UInt16?

        init(_ form: ReviewForm) {
            self.form = form
            draft = form.check.draft
            progress = ReviewProgress(form.check)
            year = form.check.draft.year
        }

        /// A first text waits for the terms.
        var needsTerms: Bool { !form.termsAccepted && form.check.textUsed > 0 }
    }

    var body: some View {
        Form {
            Group {
                if locked {
                    Text(t("courseReviews.mineLocked")).foregroundStyle(Theme.muted)
                    Button(t("common.retry")) { Task { await unlock() } }
                } else if let editing = Binding($editing) {
                    fields(editing)
                } else if failed {
                    Button(t("common.retry")) { Task { await load() } }
                }
            }
            .themedRows()
        }
        .themedList()
        .disabled(page.busy)
        .overlay { if editing == nil && !failed { ProgressView() } }
        .navigationTitle((locked ? nil : editing?.form.title) ?? t("courseReviews.write"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if !locked, let editing {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("courseReviews.submit")) { Task { await submit(editing) } }
                        .disabled(page.busy || !editing.form.check.sendable || (editing.needsTerms && !acceptTerms))
                }
            }
        }
        .task { if editing == nil { await load() } }
        // A newer change ends the check of the one before it.
        .task(id: editing?.draft) { await check() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background {
                hidings += 1
                locked = editing?.form.existing == true
            } else if phase == .active, !page.busy {
                if locked { Task { await unlock() } } else if editing == nil { Task { await load() } }
            }
        }
        .reviewPageFeedback(page)
    }

    @ViewBuilder
    private func fields(_ editing: Binding<Editing>) -> some View {
        let form = editing.wrappedValue.form
        Section {
            teachers(form, editing.draft)
            year(editing.wrappedValue.year, editing.draft)
        } footer: {
            if form.teachersNarrow { Text(t("courseReviews.teachersNarrow")) }
        }
        ReviewFormQuestions(questions: form.check.questions, ownScore: form.ownScore,
                            draft: editing.draft, progress: editing.progress) { leave($0) }
        text(form.check, editing.draft)
        if editing.wrappedValue.needsTerms {
            Section {
                Text(t("courseReviews.terms"))
                Toggle(t("courseReviews.acceptTerms"), isOn: $acceptTerms)
            }
        }
        if form.existing {
            Section {
                Button(t("courseReviews.delete"), role: .destructive) {
                    model.notices.confirm(title: t("courseReviews.deleteConfirm"), action: t("common.delete"),
                                          destructive: true) {
                        Task { await delete(form.subject) }
                    }
                }
            }
        }
    }

    // MARK: Fields

    /// Only the form's choices; none is "not stated".
    private func teachers(_ form: ReviewForm, _ draft: Binding<ReviewDraft>) -> some View {
        let names = draft.wrappedValue.teachers
        return LabeledContent(t("courseReviews.teachers")) {
            Menu {
                Button(t("courseReviews.teachersNotStated")) { draft.wrappedValue.teachers = nil }
                ForEach(form.teacherChoices, id: \.self) { name in
                    let named = names?.contains(name) == true
                    Button {
                        let changed = named ? (names ?? []).filter { $0 != name } : (names ?? []) + [name]
                        draft.wrappedValue.teachers = changed.isEmpty ? nil : changed
                    } label: {
                        if named { Label(name, systemImage: "checkmark") } else { Text(name) }
                    }
                }
            } label: {
                Text(names.map(ReviewLabels.teachers) ?? t("courseReviews.teachersNotStated"))
                    .multilineTextAlignment(.trailing)
            }
            .disabled(form.teacherChoices.isEmpty && names == nil)
        }
    }

    /// The year Core filled in, or not stated.
    private func year(_ filled: UInt16?, _ draft: Binding<ReviewDraft>) -> some View {
        LabeledContent(t("courseReviews.year")) {
            Menu {
                Button(t("courseReviews.yearNotStated")) { draft.wrappedValue.year = nil }
                if let filled { Button(String(filled)) { draft.wrappedValue.year = filled } }
            } label: {
                Text(draft.wrappedValue.year.map { String($0) } ?? t("courseReviews.yearNotStated"))
            }
            .disabled(filled == nil)
        }
    }

    private func text(_ check: DraftCheck, _ draft: Binding<ReviewDraft>) -> some View {
        Section {
            TextField(t("courseReviews.text"), text: Binding {
                draft.wrappedValue.text ?? ""
            } set: { value in
                draft.wrappedValue.text = value.isEmpty ? nil : value
            }, axis: .vertical)
            .lineLimit(4...12)
        } header: {
            HStack {
                Text(t("courseReviews.text"))
                Spacer()
                Text(t("courseReviews.textLimit", ["count": Int(check.textUsed), "limit": Int(check.textLimit)]))
                    .monospacedDigit()
                    .foregroundStyle(check.textUsed > check.textLimit ? Theme.danger : Theme.muted)
            }
        } footer: {
            VStack(alignment: .leading, spacing: Theme.space2) {
                Text(t("courseReviews.textNote"))
                Text(t("courseReviews.aiNote"))
            }
        }
    }

    // MARK: Core

    private func load() async {
        failed = false
        let before = hidings
        let answer = await page.call(model, .form(subject: route.subject, courseId: route.courseId))
        if case let .form(value)? = answer, hidings == before {
            editing = Editing(value)
        } else {
            failed = editing == nil
        }
    }

    /// Asks Core about the draft as it stands, typing a moment after it
    /// stops. The page stays usable meanwhile, so this is no `page.call`.
    private func check() async {
        guard let asked = editing?.draft, let checked = editing?.form.check.draft, asked != checked else { return }
        if asked.tags == checked.tags {
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
        }
        do {
            guard case let .check(answer) = try await model.courseReviews(.check(draft: asked)),
                editing?.draft == asked
            else { return }
            withAnimation(.smooth(duration: Theme.motionBase)) {
                editing?.form.check = answer
                editing?.draft = answer.draft
                editing?.progress.settle(answer.questions)
            }
        } catch {
            if !Task.isCancelled { page.problem = AppModel.describe(error) }
        }
    }

    /// Next or Skip: at once when Core has seen the draft, else with its
    /// answer.
    private func leave(_ row: String) {
        guard let form = editing?.form, let draft = editing?.draft else { return }
        withAnimation(.smooth(duration: Theme.motionBase)) {
            editing?.progress.leave(row)
            if draft == form.check.draft { editing?.progress.settle(form.check.questions) }
        }
    }

    /// My reviews always asks for the check; the form does not, once the review
    /// is gone.
    private func unlock() async {
        let before = hidings
        let answer = await page.call(model, .mine)
        if answer != nil, hidings == before { locked = false }
    }

    private func submit(_ editing: Editing) async {
        let action = ReviewAction.submit(drafts: [editing.draft], acceptTerms: editing.needsTerms && acceptTerms)
        if case .done? = await page.call(model, action) {
            model.notices.show(t("courseReviews.submitted"))
            dismiss()
        }
    }

    private func delete(_ subject: String) async {
        if case .done? = await page.call(model, .delete(subject: subject)) { dismiss() }
    }
}
