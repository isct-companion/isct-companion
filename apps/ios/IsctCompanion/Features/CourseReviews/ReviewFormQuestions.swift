import IsctCore
import SwiftUI

/// Where the author is in Core's questions.
struct ReviewProgress {
    /// Answered or skipped; each stands as one line.
    private var passed: Set<String>
    /// A passed question opened again.
    private var reopened: String?
    /// The question being left. It closes once Core has said what is asked
    /// after its answer, so a question that answer rules out never shows.
    private var leaving: String?

    init(_ check: DraftCheck) {
        passed = Set(check.questions.filter { $0.answered(in: check.draft) }.map(\.row))
    }

    func open(_ questions: [FormQuestion]) -> String? {
        reopened ?? questions.first { !passed.contains($0.row) }?.row
    }

    func isPassed(_ row: String) -> Bool { passed.contains(row) }

    mutating func reopen(_ row: String) {
        reopened = row
        leaving = nil
    }

    mutating func leave(_ row: String) { leaving = row }

    mutating func stay() { leaving = nil }

    /// Core has checked the draft as it stands.
    mutating func settle(_ questions: [FormQuestion]) {
        if let leaving {
            passed.insert(leaving)
            if reopened == leaving { reopened = nil }
        }
        leaving = nil
        passed.formIntersection(questions.map(\.row))
    }
}

extension FormQuestion {
    func chosen(in draft: ReviewDraft) -> [String] { draft.tags.filter(tags.contains) }

    func answered(in draft: ReviewDraft) -> Bool {
        score ? draft.score != nil : !chosen(in: draft).isEmpty
    }
}

/// Core's questions one at a time: those answered or skipped are lines that
/// open again with a tap, the current one is open, later ones do not show.
struct ReviewFormQuestions: View {
    let questions: [FormQuestion]
    let ownScore: UInt8?
    @Binding var draft: ReviewDraft
    @Binding var progress: ReviewProgress
    /// Leaves a question, answered or not.
    let leave: (String) -> Void

    var body: some View {
        let open = progress.open(questions)
        Section {
            ForEach(questions, id: \.row) { question in
                if question.row == open {
                    current(question)
                } else if progress.isPassed(question.row) {
                    Button {
                        withAnimation(.smooth(duration: Theme.motionBase)) { progress.reopen(question.row) }
                    } label: {
                        LabeledContent(ReviewLabels.row(question.row)) {
                            Text(answer(question)).multilineTextAlignment(.trailing)
                        }
                    }
                    .foregroundStyle(Theme.ink)
                }
            }
        }
    }

    private func answer(_ question: FormQuestion) -> String {
        let said = question.score
            ? draft.score.map { [String($0)] } ?? []
            : question.chosen(in: draft).map(ReviewLabels.tag)
        return said.isEmpty ? "—" : said.joined(separator: "・")
    }

    private func current(_ question: FormQuestion) -> some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            Text(ReviewLabels.row(question.row)).font(.section).foregroundStyle(Theme.ink)
            if question.score {
                ReviewScoreField(score: $draft.score)
                if draft.score == nil, let ownScore {
                    ReviewOwnScoreButton(ownScore: ownScore, score: $draft.score)
                }
                Text(t("courseReviews.scoreNote")).font(.footnote).foregroundStyle(Theme.muted)
            } else {
                tags(question)
            }
            Button(t(question.answered(in: draft) ? "courseReviews.next" : "courseReviews.skip")) {
                leave(question.row)
            }
            .fontWeight(.semibold)
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .buttonStyle(.borderless)
        .padding(.vertical, Theme.space2)
    }

    /// The answers as chips. One answer alone leads on; tapped again it is
    /// taken back and the question stays.
    private func tags(_ question: FormQuestion) -> some View {
        FlowLayout {
            ForEach(question.tags, id: \.self) { tag in
                let chosen = draft.tags.contains(tag)
                Button {
                    if chosen {
                        draft.tags.removeAll { $0 == tag }
                        progress.stay()
                    } else {
                        if question.single { draft.tags.removeAll(where: question.tags.contains) }
                        draft.tags.append(tag)
                        if question.single { progress.leave(question.row) }
                    }
                } label: {
                    ReviewChip(title: ReviewLabels.tag(tag), selected: chosen)
                }
            }
        }
    }
}

/// A 0–100 score, or none. What would be no score is not taken.
struct ReviewScoreField: View {
    @Binding var score: UInt8?
    @State private var typed = ""

    var body: some View {
        TextField(t("courseReviews.score"), text: $typed)
            .keyboardType(.numberPad)
            .onChange(of: typed) { before, typed in
                if typed.isEmpty {
                    score = nil
                } else if let value = UInt8(typed), value <= 100 {
                    score = value
                } else {
                    self.typed = before
                }
            }
            .onChange(of: score, initial: true) { _, score in
                if UInt8(typed) != score { typed = score.map { String($0) } ?? "" }
            }
    }
}

/// Fills in the mark from the school's records, only when pressed.
struct ReviewOwnScoreButton: View {
    let ownScore: UInt8
    @Binding var score: UInt8?

    var body: some View {
        Button(t("courseReviews.useOwnScore", ["score": Int(ownScore)])) { score = ownScore }
            .font(.footnote.weight(.semibold))
    }
}
