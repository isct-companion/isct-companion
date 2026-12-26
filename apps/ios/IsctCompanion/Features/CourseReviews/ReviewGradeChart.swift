import Charts
import IsctCore
import SwiftUI

/// The self-reported grades of one teacher or group: a bar for each band
/// with its count.
struct ReviewGradeChart: View {
    let grades: GradeBands
    /// Whether to say that few gave a grade; not again where few answered.
    let warns: Bool
    @ScaledMetric(relativeTo: .caption2) private var height: CGFloat = 96

    /// Fewer people than this leave the bars short: one mark is no full bar.
    private static let full = 5

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            Text(t("courseReviews.grades")).font(.footnote).foregroundStyle(Theme.muted)
            if grades.few && warns { ReviewFewLabel() }
            let most = grades.bands.map { Int($0.count) }.max() ?? 0
            if most > 0 {
                Chart(grades.bands, id: \.band) { band in
                    BarMark(x: .value(t("courseReviews.score"), ReviewLabels.band(band.band)),
                            y: .value(t("courseReviews.grades"), Int(band.count)))
                        .cornerRadius(Theme.radiusChip)
                        .foregroundStyle(Theme.accent)
                        .annotation(position: .top) {
                            if band.count > 0 {
                                Text(verbatim: String(band.count))
                                    .font(.caption2.monospacedDigit())
                                    .foregroundStyle(Theme.muted)
                            }
                        }
                        .accessibilityLabel(ReviewLabels.band(band.band))
                        .accessibilityValue(t("courseReviews.people", ["count": Int(band.count)]))
                }
                .chartYScale(domain: 0...max(Self.full, most))
                .chartYAxis(.hidden)
                .chartXAxis { AxisMarks { AxisValueLabel() } }
                .frame(height: height)
            }
            if grades.passed > 0 {
                Text(t("courseReviews.passed", ["count": Int(grades.passed)])).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
        .padding(.vertical, Theme.space1)
    }
}
