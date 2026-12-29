import IsctCore
import IsctWidgets
import SwiftUI

extension Theme {
    /// A count's shade: `share` of the people or marks, `hue` mixed into the
    /// card (design/tokens `heat`).
    static func heat(_ hue: Color, _ share: Float) -> Color {
        mix(hue, IsctTokens.heatLow + (IsctTokens.heatHigh - IsctTokens.heatLow) * Double(share), into: surface)
    }
}

/// Opposite answers on one bar around its centre line, each with its count.
/// Core gives the places.
struct ReviewOpposedBar: View {
    let row: OpposedRow
    @ScaledMetric(relativeTo: .caption) private var height: CGFloat = 22
    /// One of many people still shows its count.
    @ScaledMetric(relativeTo: .caption) private var narrowest: CGFloat = 16

    var body: some View {
        GeometryReader { space in
            let width = space.size.width
            Rectangle().fill(Theme.muted.opacity(0.5))
                .frame(width: 1, height: height + 2 * Theme.space1)
                .position(x: width / 2, y: height / 2)
            if row.left.count > 0 {
                // It grows away from the centre.
                let length = max(narrowest, CGFloat(row.left.length) * width)
                part(row.left, Theme.sideLeft, from: CGFloat(row.left.start + row.left.length) * width - length, length)
            }
            if let middle = row.middle {
                part(middle, Theme.sideMiddle, from: CGFloat(middle.start) * width, CGFloat(middle.length) * width)
            }
            if row.right.count > 0 {
                part(row.right, Theme.sideRight, from: CGFloat(row.right.start) * width,
                     max(narrowest, CGFloat(row.right.length) * width))
            }
        }
        .frame(height: height)
        .accessibilityElement()
        .accessibilityLabel(said)
    }

    private func part(_ part: Segment, _ color: Color, from start: CGFloat, _ length: CGFloat) -> some View {
        Text(verbatim: String(part.count))
            .font(.caption.monospacedDigit())
            .foregroundStyle(Theme.ink)
            .fixedSize()
            .frame(width: length, height: height)
            .background(color, in: RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous))
            .offset(x: start)
    }

    private var said: String {
        [row.left, row.middle, row.right].compactMap { $0 }.filter { $0.count > 0 }
            .map { "\(ReviewLabels.tag($0.tag)) \($0.count)" }
            .joined(separator: ", ")
    }
}

/// Self-reported grades as one cell for each band: its count, darker the more
/// of the marks it holds.
struct ReviewGradeStrip: View {
    let bands: [GradeBand]

    var body: some View {
        HStack(spacing: Theme.space1) {
            ForEach(bands, id: \.band) { band in
                Text(verbatim: band.count > 0 ? String(band.count) : " ")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Theme.ink)
                    .padding(.vertical, Theme.space1)
                    .frame(maxWidth: .infinity)
                    .background(band.count > 0 ? Theme.heat(Theme.ok, band.share) : Theme.surface2,
                                in: RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous))
            }
        }
        .saysGrades(bands)
    }
}

/// One teacher's grades as columns, each as high as its part of the marks,
/// with its count on top.
struct ReviewGradeColumns: View {
    let bands: [GradeBand]
    @ScaledMetric(relativeTo: .caption) private var full: CGFloat = 72
    @ScaledMetric(relativeTo: .caption) private var width: CGFloat = 26

    var body: some View {
        VStack(spacing: Theme.space1) {
            HStack(alignment: .bottom, spacing: Theme.space1) {
                ForEach(bands, id: \.band) { band in
                    VStack(spacing: Theme.space1) {
                        if band.count > 0 {
                            Text(verbatim: String(band.count))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(Theme.ink)
                        }
                        UnevenRoundedRectangle(topLeadingRadius: Theme.radiusCourseMarker,
                                               topTrailingRadius: Theme.radiusCourseMarker, style: .continuous)
                            .fill(Theme.ok)
                            .frame(width: width, height: CGFloat(band.share) * full)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            Divider()
            HStack(spacing: Theme.space1) {
                ForEach(bands, id: \.band) { band in
                    Text(ReviewLabels.band(band.band))
                        .font(.caption2)
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .frame(maxWidth: .infinity)
                }
            }
        }
        .saysGrades(bands)
    }
}

private extension View {
    /// Reads a drawing of `bands` as one element.
    func saysGrades(_ bands: [GradeBand]) -> some View {
        accessibilityElement()
            .accessibilityLabel(t("courseReviews.grades"))
            .accessibilityValue(bands.filter { $0.count > 0 }
                .map { "\(ReviewLabels.band($0.band)) \($0.count)" }
                .joined(separator: ", "))
    }
}

/// The bands a column of strips stands under.
struct ReviewGradeHead: View {
    let bands: [GradeBand]

    var body: some View {
        HStack(spacing: Theme.space1) {
            ForEach(bands, id: \.band) { band in
                // The lowest mark of a band is enough above a column.
                Text(verbatim: band.band == "fail" ? ReviewLabels.band(band.band) : band.band)
                    .font(.caption2)
                    .foregroundStyle(Theme.muted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(maxWidth: .infinity)
            }
        }
        .accessibilityHidden(true)
    }
}
