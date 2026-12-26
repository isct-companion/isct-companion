import IsctCore
import SwiftUI

/// A subject's teachers compared, then what was said of the one picked over
/// some years; `comments` stand under it.
struct ReviewTeacherSections<Comments: View>: View {
    let blocks: [TeacherBlock]
    @ViewBuilder let comments: (ReviewPeriod) -> Comments
    @State private var teacher = ""
    @State private var years = ""

    var body: some View {
        if let block = blocks.first(where: { ReviewLabels.title($0) == teacher }) ?? blocks.first,
            let period = block.periods.first(where: { ReviewLabels.period($0) == years }) ?? block.periods.first {
            if blocks.count > 1 {
                ReviewTeacherTable(blocks: blocks, picked: ReviewLabels.title(block)) { name in
                    teacher = name
                    years = ""
                }
            }
            Section {
                Text(ReviewLabels.title(block)).font(.section).foregroundStyle(Theme.ink)
                yearPicker(block, period)
                if period.few { ReviewFewLabel() }
                if !period.opposed.isEmpty { opposed(period.opposed) }
                if let grades = period.grades { marks(grades, warns: !period.few) }
                ForEach(period.groups, id: \.group) { answers($0) }
            }
            comments(period)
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

    /// The opposed questions share the centre line; the two answers stand
    /// above the ends of their bar.
    private func opposed(_ rows: [OpposedRow]) -> some View {
        VStack(spacing: Theme.space5) {
            ForEach(rows, id: \.row) { row in
                VStack(spacing: Theme.space2) {
                    HStack {
                        side(row.left)
                        Spacer()
                        side(row.right)
                    }
                    .font(.footnote)
                    .accessibilityHidden(true)
                    ReviewOpposedBar(row: row)
                }
            }
        }
        .padding(.vertical, Theme.space2)
    }

    private func side(_ part: Segment) -> some View {
        Text(ReviewLabels.tag(part.tag)).foregroundStyle(part.count > 0 ? Theme.ink : Theme.muted)
    }

    private func marks(_ grades: GradeBands, warns: Bool) -> some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            Text(t("courseReviews.grades")).font(.footnote).foregroundStyle(Theme.muted)
            if grades.few && warns { ReviewFewLabel() }
            if grades.bands.contains(where: { $0.count > 0 }) { ReviewGradeColumns(bands: grades.bands) }
            if grades.passed > 0 {
                Text(t("courseReviews.passed", ["count": Int(grades.passed)])).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
        .padding(.vertical, Theme.space1)
    }

    private func answers(_ group: TagGroup) -> some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            Text(ReviewLabels.group(group.group)).font(.footnote).foregroundStyle(Theme.muted)
            FlowLayout(spacing: Theme.space3) {
                ForEach(group.tags, id: \.tag) { answer($0) }
            }
        }
        .padding(.vertical, Theme.space1)
    }

    /// An answer with how many gave it, darker the more of the people did,
    /// and what they said more exactly.
    private func answer(_ tag: TagCount) -> some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            Text(verbatim: "\(ReviewLabels.tag(tag.tag)) \(tag.count)").font(.subheadline.monospacedDigit())
            ForEach(Array(tag.details.enumerated()), id: \.offset) { _, detail in
                Text(ReviewLabels.detail(detail)).font(.footnote)
            }
        }
        .foregroundStyle(Theme.ink)
        .padding(.horizontal, Theme.space4)
        .padding(.vertical, Theme.space2)
        .background(Theme.heat(Theme.muted, tag.share),
                    in: RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

/// The teachers one under another, so what was said of them is read down the
/// columns; a tap picks one.
private struct ReviewTeacherTable: View {
    let blocks: [TeacherBlock]
    let picked: String
    let pick: (String) -> Void
    @State private var open = false

    /// Teachers shown before the rest is unfolded.
    private static let shown = 5

    var body: some View {
        Section {
            head
            ForEach(open ? blocks : Array(blocks.prefix(Self.shown)), id: \.teachers) { block in
                let name = ReviewLabels.title(block)
                Button { pick(name) } label: { row(block, name) }
                    .buttonStyle(.plain)
                    .listRowBackground(name == picked ? Theme.accentSoft : Theme.surface)
                    .accessibilityAddTraits(name == picked ? .isSelected : [])
            }
            if blocks.count > Self.shown {
                Button(open ? t("common.showLess") : t("common.countMore", ["count": blocks.count - Self.shown])) {
                    withAnimation(.smooth(duration: Theme.motionBase)) { open.toggle() }
                }
                .font(.footnote)
            }
        }
    }

    /// Names the two columns.
    private var head: some View {
        HStack(spacing: Theme.space6) {
            HStack {
                if let row = blocks.compactMap(\.compared.recommend).first {
                    ReviewThumb(tag: row.left.tag)
                    Spacer()
                    ReviewThumb(tag: row.right.tag)
                }
            }
            .font(.caption2)
            .foregroundStyle(Theme.muted)
            .frame(maxWidth: .infinity)
            ReviewGradeHead(bands: blocks.map(\.compared.bands).first { !$0.isEmpty } ?? [])
                .frame(maxWidth: .infinity)
        }
        .accessibilityHidden(true)
    }

    private func row(_ block: TeacherBlock, _ name: String) -> some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            HStack(spacing: Theme.space3) {
                Text(name).foregroundStyle(Theme.ink)
                Spacer()
                if block.compared.early {
                    Text(t("courseReviews.early")).font(.footnote).foregroundStyle(Theme.muted)
                }
                HStack(spacing: Theme.space1) {
                    Image(systemName: "person.2").font(.footnote)
                    Text(verbatim: String(block.compared.people)).monospacedDigit()
                }
                .foregroundStyle(Theme.muted)
                .accessibilityElement()
                    .accessibilityLabel(t("courseReviews.people", ["count": Int(block.compared.people)]))
            }
            HStack(spacing: Theme.space6) {
                Group {
                    if let recommend = block.compared.recommend { ReviewOpposedBar(row: recommend) } else { Color.clear }
                }
                .frame(maxWidth: .infinity)
                Group {
                    if block.compared.bands.isEmpty { Color.clear } else { ReviewGradeStrip(bands: block.compared.bands) }
                }
                .frame(maxWidth: .infinity)
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .contentShape(Rectangle())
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
