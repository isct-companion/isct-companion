import IsctCore
import SwiftUI

/// The review form for one subject: Core's rows, its draft (from the course
/// or the person's earlier review) and its limits. Nothing is required; Core
/// says what goes with what.
struct ReviewFormScreen: View {
    let route: ReviewFormRoute
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var page = ReviewPage()
    @State private var form: ReviewForm?
    @State private var draft = ReviewDraft(subject: "", tags: [], aiDropped: [], year: nil, teachers: nil, score: nil, text: nil)
    @State private var failed = false
    @State private var moreOpen = false
    @State private var acceptTerms = false

    var body: some View {
        Form {
            Group {
                if let form {
                    ReviewDraftFields(form: form, draft: $draft, moreOpen: $moreOpen)
                    if needsTerms(form) {
                        Section {
                            Text(t("courseReviews.terms"))
                            Toggle(t("courseReviews.acceptTerms"), isOn: $acceptTerms)
                        }
                    }
                    Section {} footer: {
                        VStack(alignment: .leading, spacing: Theme.space2) {
                            Text(t("courseReviews.nothingRequired"))
                            Text(t("courseReviews.aiNote"))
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
                } else if failed {
                    Button(t("common.retry")) { Task { await load() } }
                }
            }
            .themedRows()
        }
        .themedList()
        .disabled(page.busy)
        .overlay { if form == nil && !failed { ProgressView() } }
        .navigationTitle(form?.title ?? t("courseReviews.write"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let form {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("courseReviews.submit")) { Task { await submit(form) } }
                        .disabled(page.busy || !Self.hasContent(draft) || (needsTerms(form) && !acceptTerms))
                }
            }
        }
        .task { if form == nil { await load() } }
        .reviewPageFeedback(page)
    }

    /// A first comment waits for the terms.
    private func needsTerms(_ form: ReviewForm) -> Bool {
        !form.termsAccepted && !(draft.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// One of tags, a score or a text.
    static func hasContent(_ draft: ReviewDraft) -> Bool {
        !draft.tags.isEmpty || draft.score != nil || !(draft.text ?? "").isEmpty
    }

    private func load() async {
        failed = false
        if case let .form(value)? = await page.call(model, .form(subject: route.subject, courseId: route.courseId)) {
            form = value
            draft = value.draft
        } else {
            failed = form == nil
        }
    }

    private func submit(_ form: ReviewForm) async {
        if case .done? = await page.call(model, .submit(drafts: [draft], acceptTerms: needsTerms(form) && acceptTerms)) {
            dismiss()
        }
    }

    private func delete(_ subject: String) async {
        if case .done? = await page.call(model, .delete(subject: subject)) {
            dismiss()
        }
    }
}

/// The form's fields over one draft: who taught it and when, Core's rows,
/// the score and the comment. "Review my courses" opens the same fields.
struct ReviewDraftFields: View {
    let form: ReviewForm
    @Binding var draft: ReviewDraft
    @Binding var moreOpen: Bool

    /// Rows about the exam go once the answer is that there was none.
    private var rows: [FormRow] {
        let noExam = draft.tags.contains(form.hidesExam)
        return form.rows.filter { !(noExam && $0.exam) }
    }

    var body: some View {
        Section {
            teachers
            year
        } footer: {
            if form.teachersNarrow { Text(t("courseReviews.teachersNarrow")) }
        }
        ForEach(rows.filter { !$0.more }, id: \.row) { row in
            Section(ReviewLabels.row(row.row)) { ReviewTagPicker(row: row, tags: $draft.tags) }
        }
        let more = rows.filter(\.more)
        if !more.isEmpty {
            Section {
                DisclosureGroup(t("courseReviews.more"), isExpanded: $moreOpen) {
                    ForEach(more, id: \.row) { row in
                        VStack(alignment: .leading, spacing: Theme.space2) {
                            Text(ReviewLabels.row(row.row)).font(.footnote).foregroundStyle(Theme.muted)
                            ReviewTagPicker(row: row, tags: $draft.tags)
                        }
                    }
                }
            }
        }
        Section {
            ReviewScoreField(score: $draft.score)
        } footer: {
            Text(t("courseReviews.scoreNote"))
        }
        Section {
            TextField(t("courseReviews.text"), text: text, axis: .vertical)
                .lineLimit(4...12)
        } header: {
            HStack {
                Text(t("courseReviews.text"))
                Spacer()
                Text(t("courseReviews.textLimit", ["count": (draft.text ?? "").count, "limit": Int(form.textLimit)]))
                    .monospacedDigit()
            }
        } footer: {
            Text(t("courseReviews.textNote"))
        }
    }

    /// Only the form's choices; none is "not stated".
    private var teachers: some View {
        LabeledContent(t("courseReviews.teachers")) {
            Menu {
                Button(t("courseReviews.teachersNotStated")) { draft.teachers = nil }
                ForEach(form.teacherChoices, id: \.self) { name in
                    let named = draft.teachers?.contains(name) == true
                    Button {
                        var names = draft.teachers ?? []
                        if named { names.removeAll { $0 == name } } else { names.append(name) }
                        draft.teachers = names.isEmpty ? nil : names
                    } label: {
                        if named { Label(name, systemImage: "checkmark") } else { Text(name) }
                    }
                }
            } label: {
                Text(draft.teachers.map(ReviewLabels.teachers) ?? t("courseReviews.teachersNotStated"))
                    .multilineTextAlignment(.trailing)
            }
            .disabled(form.teacherChoices.isEmpty && draft.teachers == nil)
        }
    }

    /// The year Core filled in, or not stated.
    @ViewBuilder
    private var year: some View {
        let filled = form.draft.year
        LabeledContent(t("courseReviews.year")) {
            Menu {
                Button(t("courseReviews.noYear")) { draft.year = nil }
                if let filled { Button(String(filled)) { draft.year = filled } }
            } label: {
                Text(draft.year.map { String($0) } ?? t("courseReviews.noYear"))
            }
            .disabled(filled == nil)
        }
    }

    private var text: Binding<String> {
        Binding {
            draft.text ?? ""
        } set: { value in
            let kept = String(value.prefix(Int(form.textLimit)))
            draft.text = kept.isEmpty ? nil : kept
        }
    }
}

/// One row's tags as chips: a single row keeps one (a second tap clears
/// it), a many row any number.
struct ReviewTagPicker: View {
    let row: FormRow
    @Binding var tags: [String]

    var body: some View {
        FlowLayout {
            ForEach(row.tags, id: \.self) { tag in
                let chosen = tags.contains(tag)
                Button {
                    if chosen {
                        tags.removeAll { $0 == tag }
                    } else {
                        if row.single { tags.removeAll { row.tags.contains($0) } }
                        tags.append(tag)
                    }
                } label: {
                    ReviewChip(title: ReviewLabels.tag(tag), selected: chosen)
                }
                .buttonStyle(.borderless)
            }
        }
        .padding(.vertical, Theme.space2)
    }
}

/// A 0–100 score, or none.
struct ReviewScoreField: View {
    @Binding var score: UInt8?
    var title = t("courseReviews.score")

    var body: some View {
        TextField(title, text: Binding {
            score.map { String($0) } ?? ""
        } set: { value in
            let digits = value.filter { $0.isASCII && $0.isNumber }
            score = digits.isEmpty ? nil : UInt8(min(Int(digits.prefix(3)) ?? 0, 100))
        })
        .keyboardType(.numberPad)
    }
}
