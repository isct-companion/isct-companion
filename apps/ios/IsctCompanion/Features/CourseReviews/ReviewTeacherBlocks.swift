import IsctCore
import SwiftUI

/// What was said of each teacher or group who taught together, apart. From a
/// class, its own teachers come first and the others start folded.
struct ReviewTeacherBlocks: View {
    let blocks: [TeacherBlock]
    @State private var othersOpen = false

    var body: some View {
        let own = blocks.filter(\.thisClass)
        let open = own.isEmpty ? blocks : own
        let others = own.isEmpty ? [] : blocks.filter { !$0.thisClass }
        ReviewGradeComparison(blocks: open)
        ForEach(open, id: \.teachers) { block in
            Section(ReviewLabels.title(block)) { periods(block) }
        }
        if !others.isEmpty {
            Section {
                DisclosureGroup(t("courseReviews.otherTeachers"), isExpanded: $othersOpen) {
                    ForEach(others, id: \.teachers) { block in
                        VStack(alignment: .leading, spacing: Theme.space5) {
                            Text(ReviewLabels.title(block)).font(.section).foregroundStyle(Theme.ink)
                            periods(block)
                        }
                    }
                }
            }
        }
        if Self.hasPast(othersOpen ? blocks : open) {
            Section {} footer: { Text(t("courseReviews.pastLegend")) }
        }
    }

    private func periods(_ block: TeacherBlock) -> some View {
        ForEach(block.periods, id: \.early) { ReviewPeriodView(period: $0) }
    }

    /// Whether any count shown comes from earlier years' reviews.
    private static func hasPast(_ blocks: [TeacherBlock]) -> Bool {
        blocks.contains { block in
            block.periods.contains { $0.people.contains { $0.source == .past } }
        }
    }
}

/// One teacher's recent years, or 2021 and before: who reviewed, by year,
/// then each question with its answers side by side, then the grades.
private struct ReviewPeriodView: View {
    let period: ReviewPeriod

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            VStack(alignment: .leading, spacing: Theme.space1) {
                if period.early {
                    Text(t("courseReviews.early")).font(.section).foregroundStyle(Theme.ink)
                    Text(t("courseReviews.earlyNote"))
                }
                if !period.people.isEmpty { Text(ReviewLabels.years(period.people)) }
                if period.few { Text(t("courseReviews.few")) }
            }
            .font(.footnote)
            .foregroundStyle(Theme.muted)
            ForEach(period.rows, id: \.row) { row in
                VStack(alignment: .leading, spacing: Theme.space2) {
                    Text(ReviewLabels.row(row.row)).font(.footnote).foregroundStyle(Theme.muted)
                    FlowLayout {
                        ForEach(row.tags, id: \.tag) { ReviewTagCount(tag: $0) }
                    }
                }
            }
            if let grades = period.grades { ReviewGradeChart(grades: grades) }
        }
        .padding(.vertical, Theme.space2)
    }
}

/// A tag with how many people gave it, who they are by year, and what they
/// said more exactly.
private struct ReviewTagCount: View {
    let tag: TagCount

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            ReviewChip(title: ReviewLabels.tag(tag.tag), count: tag.count)
            Group {
                Text(ReviewLabels.years(tag.years))
                ForEach(Array(tag.details.enumerated()), id: \.offset) { _, detail in
                    Text(ReviewLabels.detail(detail))
                }
            }
            .font(.caption2)
            .foregroundStyle(Theme.muted)
            .padding(.horizontal, Theme.space2)
        }
        .accessibilityElement(children: .combine)
    }
}
