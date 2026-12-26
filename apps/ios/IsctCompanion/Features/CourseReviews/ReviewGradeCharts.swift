import Charts
import IsctCore
import SwiftUI

/// The self-reported grades of one teacher or group: a bar for each band
/// with its count, and what to know when reading them.
struct ReviewGradeChart: View {
    let grades: GradeBands
    @ScaledMetric(relativeTo: .caption2) private var height: CGFloat = 120

    private var notes: [String] {
        var notes: [String] = []
        if grades.passed > 0 { notes.append(t("courseReviews.passed", ["count": Int(grades.passed)])) }
        notes.append(t("courseReviews.gradesVoluntary"))
        if grades.few { notes.append(t("courseReviews.few")) }
        return notes
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            Text(t("courseReviews.grades")).font(.footnote).foregroundStyle(Theme.muted)
            if grades.bands.contains(where: { $0.count > 0 }) {
                Chart(grades.bands, id: \.band) { band in
                    BarMark(x: .value(t("courseReviews.score"), ReviewLabels.band(band.band)),
                            y: .value(t("courseReviews.grades"), Int(band.count)))
                        .cornerRadius(Theme.radiusChip)
                        .foregroundStyle(Theme.accent)
                        .annotation(position: .top) {
                            Text(verbatim: String(band.count))
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(Theme.muted)
                        }
                        .accessibilityLabel(ReviewLabels.band(band.band))
                        .accessibilityValue(t("courseReviews.people", ["count": Int(band.count)]))
                }
                .chartYAxis(.hidden)
                .chartXAxis { AxisMarks { AxisValueLabel() } }
                .frame(height: height)
            }
            ForEach(notes, id: \.self) { Text($0).font(.footnote).foregroundStyle(Theme.muted) }
        }
    }
}

/// Several teachers' recent grades under each other: one bar for each, split
/// into the bands with their counts. Nothing with fewer than two to compare.
struct ReviewGradeComparison: View {
    private struct Graded {
        let title: String
        let bands: [GradeBand]
    }

    private let graded: [Graded]
    @ScaledMetric(relativeTo: .caption2) private var height: CGFloat = 24

    init(blocks: [TeacherBlock]) {
        graded = blocks.compactMap { block in
            guard let grades = block.periods.first(where: { !$0.early })?.grades,
                grades.bands.contains(where: { $0.count > 0 })
            else { return nil }
            return Graded(title: ReviewLabels.title(block), bands: grades.bands)
        }
    }

    var body: some View {
        if graded.count > 1 {
            Section(t("courseReviews.gradesCompare")) {
                VStack(alignment: .leading, spacing: Theme.space5) {
                    ForEach(graded, id: \.title) { bar($0.title, $0.bands) }
                    legend(graded[0].bands)
                }
                .padding(.vertical, Theme.space2)
            }
        }
    }

    private func bar(_ title: String, _ bands: [GradeBand]) -> some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            Text(title).font(.footnote).foregroundStyle(Theme.ink)
            Chart(bands.filter { $0.count > 0 }, id: \.band) { band in
                BarMark(x: .value(t("courseReviews.grades"), Int(band.count)),
                        y: .value(t("courseReviews.teachers"), title),
                        height: .ratio(1), stacking: .normalized)
                    .foregroundStyle(Self.tint(band.band))
                    .annotation(position: .overlay) {
                        Text(verbatim: String(band.count))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(Theme.ink)
                    }
                    .accessibilityLabel("\(title) \(ReviewLabels.band(band.band))")
                    .accessibilityValue(t("courseReviews.people", ["count": Int(band.count)]))
            }
            .chartXAxis(.hidden)
            .chartYAxis(.hidden)
            .frame(height: height)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous))
        }
    }

    private func legend(_ bands: [GradeBand]) -> some View {
        FlowLayout(spacing: Theme.space4) {
            ForEach(bands, id: \.band) { band in
                HStack(spacing: Theme.space2) {
                    Circle().fill(Self.tint(band.band)).frame(width: Theme.space4, height: Theme.space4)
                    Text(ReviewLabels.band(band.band)).font(.caption2).foregroundStyle(Theme.muted)
                }
            }
        }
        .accessibilityHidden(true)
    }

    /// The higher the band, the deeper the accent; pale enough that the
    /// counts read in ink. The desktop's steps.
    private static func tint(_ band: String) -> Color {
        switch band {
        case "fail": Theme.danger.opacity(0.15)
        case "60": Theme.accent.opacity(0.22)
        case "70": Theme.accent.opacity(0.29)
        case "80": Theme.accent.opacity(0.36)
        default: Theme.accent.opacity(0.43)
        }
    }
}
