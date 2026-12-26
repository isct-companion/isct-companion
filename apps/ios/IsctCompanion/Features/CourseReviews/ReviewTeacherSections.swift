import IsctCore
import SwiftUI

/// What was said of one teacher or group over some years. Both are picked
/// above it, so nothing below has to say whose or when; `comments` stand
/// under the counts.
struct ReviewTeacherSections<Comments: View>: View {
    let blocks: [TeacherBlock]
    @ViewBuilder let comments: (ReviewPeriod) -> Comments
    @State private var teacher = ""
    @State private var years = ""

    var body: some View {
        if let block = blocks.first(where: { ReviewLabels.title($0) == teacher }) ?? blocks.first,
            let period = block.periods.first(where: { ReviewLabels.period($0) == years }) ?? block.periods.first {
            Section {
                teacherPicker(block)
                yearPicker(block, period)
                if period.few { ReviewFewLabel() }
            }
            Section {
                ForEach(period.rows, id: \.row) { row in
                    answers(row)
                }
                if let grades = period.grades {
                    ReviewGradeChart(grades: grades, warns: !period.few)
                }
            }
            comments(period)
        }
    }

    /// One teacher is a line; several are a menu, however many they are.
    @ViewBuilder
    private func teacherPicker(_ shown: TeacherBlock) -> some View {
        if blocks.count == 1 {
            Text(ReviewLabels.title(shown)).font(.section).foregroundStyle(Theme.ink)
        } else {
            Picker(t("courseReviews.teachers"), selection: Binding {
                ReviewLabels.title(shown)
            } set: { name in
                teacher = name
                years = ""
            }) {
                ForEach(blocks, id: \.teachers) { block in
                    Text(verbatim: "\(ReviewLabels.title(block)) · \(block.periods.first?.people ?? 0)")
                        .tag(ReviewLabels.title(block))
                }
            }
            .pickerStyle(.menu)
        }
    }

    @ViewBuilder
    private func yearPicker(_ block: TeacherBlock, _ shown: ReviewPeriod) -> some View {
        if block.periods.count == 1 {
            LabeledContent(ReviewLabels.period(shown), value: t("courseReviews.people", ["count": Int(shown.people)]))
        } else {
            Picker(t("courseReviews.year"), selection: Binding {
                ReviewLabels.period(shown)
            } set: { years = $0 }) {
                ForEach(block.periods, id: \.self) { period in
                    Text(verbatim: "\(ReviewLabels.period(period)) · \(period.people)")
                        .tag(ReviewLabels.period(period))
                }
            }
            .pickerStyle(.menu)
        }
    }

    private func answers(_ row: TagRow) -> some View {
        VStack(alignment: .leading, spacing: Theme.space2) {
            Text(ReviewLabels.row(row.row)).font(.footnote).foregroundStyle(Theme.muted)
            FlowLayout(spacing: Theme.space5) {
                ForEach(row.tags, id: \.tag) { answer($0) }
            }
        }
        .padding(.vertical, Theme.space1)
    }

    /// An answer with how many gave it, and what they said more exactly.
    private func answer(_ tag: TagCount) -> some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            HStack(spacing: Theme.space2) {
                Text(ReviewLabels.tag(tag.tag)).foregroundStyle(Theme.ink)
                Text(verbatim: String(tag.count)).monospacedDigit().foregroundStyle(Theme.muted)
            }
            ForEach(Array(tag.details.enumerated()), id: \.offset) { _, detail in
                Text(ReviewLabels.detail(detail)).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Few people answered: what stands here may not speak for the class.
struct ReviewFewLabel: View {
    var body: some View {
        Label(t("courseReviews.few"), systemImage: "exclamationmark.triangle.fill")
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Theme.warn)
    }
}
