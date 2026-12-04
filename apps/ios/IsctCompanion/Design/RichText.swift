import IsctCore
import SwiftUI

/// LMS text as Core read it (`ReaderDoc`) in native text: paragraphs, lists,
/// emphasis and links keep their shape in the app's text styles, so dark mode
/// and Dynamic Type apply. Runs of text blocks share one `Text`, so a
/// selection spans them; tables are a grid with Core's lesson marks, file
/// lists a card of file rows. A web link opens as Core decides for the course
/// (`MaterialOpening`): a file in Quick Look, a school page in its in-app
/// view, anything else in the browser.
struct RichText: View {
    let text: LocalizedReaderDoc
    let courseId: String
    @State private var original = false

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            if text.original != nil {
                Button(t(original ? "lms.usePreferredLanguage" : "lms.showOriginal")) { original.toggle() }
                    .font(.subheadline.weight(.semibold))
            }
            RichDocView(doc: original ? text.original ?? text.preferred : text.preferred, courseId: courseId)
        }
    }
}

/// One document, piece by piece.
struct RichDocView: View {
    let doc: ReaderDoc
    let courseId: String
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @Environment(\.openURL) private var openURL
    @State private var opening = MaterialOpening()

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space5) {
            blocks(doc.blocks)
            ForEach(Array(doc.posts.enumerated()), id: \.element.id) { index, post in
                if index > 0 { Divider().padding(.top, Theme.space4) }
                VStack(alignment: .leading, spacing: Theme.space2) {
                    Text(post.title.isEmpty ? t("lms.announcement") : post.title)
                        .font(.headline).foregroundStyle(Theme.ink)
                    if let date = Format.date(post.postedAt) {
                        Text("\(Format.shownDate(date)) \(Format.time(date))")
                            .font(.footnote).foregroundStyle(Theme.muted)
                    }
                }
                blocks(post.blocks)
            }
        }
        .tint(Theme.accent)
        .textSelection(.enabled)
        .environment(\.openURL, OpenURLAction { url in
            let place = MaterialPlace(model: model, push: push, openURL: openURL)
            Task { await opening.open(courseId, url.absoluteString, title: "", at: place) }
            return .handled
        })
        .materialOpening(opening)
    }

    @ViewBuilder private func blocks(_ blocks: [ReaderBlock]) -> some View {
        ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
            switch block {
            case let .text(lines):
                Text(nativeText(lines)).foregroundStyle(Theme.ink)
                    .frame(maxWidth: .infinity, alignment: .leading)
            case let .table(rows): RichTable(rows: rows)
            case let .files(files):
                Card {
                    ForEach(Array(files.enumerated()), id: \.offset) { index, file in
                        if index > 0 { RowDivider() }
                        MaterialButton(title: file.name.isEmpty ? t("lms.file") : file.name, kind: .file, source: file.url, courseId: courseId)
                    }
                }
            case .rule: Divider()
            }
        }
    }

}

/// A table placed where Core put each cell (`column`, `colspan`,
/// `rowspan`): header cells muted, the row of the lesson the course is at
/// highlighted, earlier rows muted, cancelled ones struck through. Wide
/// tables scroll sideways.
private struct RichTable: View {
    let rows: [RichTableRow]

    var body: some View {
        ScrollView(.horizontal) {
            TableGrid {
                ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                    ForEach(Array(row.cells.enumerated()), id: \.offset) { _, cell in
                        let now = row.mark == .now
                        Text(attributed(cell.spans, base: cell.header ? .footnote.weight(.semibold) : .subheadline))
                            .foregroundStyle(cell.header || row.mark == .past || row.mark == .off ? Theme.muted : Theme.ink)
                            .strikethrough(row.mark == .off)
                            .padding(.horizontal, Theme.space4)
                            .padding(.vertical, Theme.space3)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                            .background(now ? Theme.accentSoft : .clear)
                            .overlay(alignment: .leading) {
                                if now && cell.column == 0 { Rectangle().fill(Theme.accent).frame(width: 3) }
                            }
                            .overlay(alignment: .bottom) { Rectangle().fill(Theme.line).frame(height: 0.5) }
                            .layoutValue(key: TableSlot.self, value: TableSlot(row: index, cell: cell))
                    }
                }
            }
        }
        .scrollIndicators(.hidden)
    }
}

/// Where a cell sits in its table's grid.
private struct TableSlot: LayoutValueKey {
    static let defaultValue = TableSlot(row: 0, column: 0, columns: 1, rows: 1)
    let row: Int
    let column: Int
    let columns: Int
    let rows: Int
}

extension TableSlot {
    init(row: Int, cell: RichTableCell) {
        self.init(row: row, column: Int(cell.column), columns: Int(cell.colspan), rows: Int(cell.rowspan))
    }
}

/// Cells at their `TableSlot`: each column as wide as its widest
/// one-column cell within 60–280 pt, each row as tall as its tallest
/// one-row cell; a cell spanning rows taller than they are deepens the last.
private struct TableGrid: SwiftUI.Layout {
    private struct Placement {
        var lefts: [CGFloat]
        var tops: [CGFloat]

        func frame(_ slot: TableSlot) -> CGRect {
            CGRect(x: lefts[slot.column], y: tops[slot.row],
                   width: lefts[slot.column + slot.columns] - lefts[slot.column],
                   height: tops[slot.row + slot.rows] - tops[slot.row])
        }
    }

    private func placement(_ subviews: Subviews) -> Placement {
        let slots = subviews.map { $0[TableSlot.self] }
        let columns = slots.map { $0.column + $0.columns }.max() ?? 0
        let rows = slots.map { $0.row + $0.rows }.max() ?? 0
        var widths = Array(repeating: CGFloat(60), count: columns)
        for (view, slot) in zip(subviews, slots) where slot.columns == 1 {
            widths[slot.column] = max(widths[slot.column], min(280, view.sizeThatFits(.unspecified).width))
        }
        let lefts = widths.reduce(into: [CGFloat(0)]) { $0.append(($0.last ?? 0) + $1) }
        let width = { (slot: TableSlot) in lefts[slot.column + slot.columns] - lefts[slot.column] }
        var heights = Array(repeating: CGFloat(0), count: rows)
        for (view, slot) in zip(subviews, slots).sorted(by: { $0.1.rows < $1.1.rows }) {
            let need = view.sizeThatFits(ProposedViewSize(width: width(slot), height: nil)).height
            let have = heights[slot.row..<slot.row + slot.rows].reduce(0, +)
            if need > have { heights[slot.row + slot.rows - 1] += need - have }
        }
        return Placement(lefts: lefts, tops: heights.reduce(into: [CGFloat(0)]) { $0.append(($0.last ?? 0) + $1) })
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let grid = placement(subviews)
        return CGSize(width: grid.lefts.last ?? 0, height: grid.tops.last ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let grid = placement(subviews)
        for view in subviews {
            let frame = grid.frame(view[TableSlot.self])
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                       anchor: .topLeading, proposal: ProposedViewSize(frame.size))
        }
    }
}

private func nativeText(_ lines: [TextLine]) -> AttributedString {
    var run = AttributedString()
    for line in lines {
        let font: Font
        switch line.style {
        case .paragraph, .listItem: font = .body
        case let .heading(level): font = level <= 1 ? .title3.weight(.semibold) : level == 2 ? .headline : .subheadline.weight(.semibold)
        case .quote: font = .body.italic()
        case .code: font = .callout.monospaced()
        }
        var prefix = AttributedString(line.prefix)
        prefix.font = .body
        run += prefix
        var text = attributed(line.spans, base: font)
        if case .quote = line.style { text.foregroundColor = Theme.muted }
        run += text
    }
    return run
}

/// Spans in the app's text style `base`, with their emphasis and links;
/// a picture reads as a link labelled by its description, to the link around
/// it or else itself.
private func attributed(_ spans: [RichSpan], base: Font) -> AttributedString {
    var out = AttributedString()
    for span in spans {
        var text = span.text
        if let image = span.image {
            text = "\(t("lms.image")): \(text.isEmpty ? URL(string: image)?.lastPathComponent ?? "" : text)"
        }
        var piece = AttributedString(text)
        var font = span.code ? base.monospaced() : base
        if span.bold { font = font.bold() }
        if span.italic { font = font.italic() }
        piece.font = font
        if span.underline { piece.underlineStyle = .single }
        if span.strike { piece.strikethroughStyle = .single }
        if let url = (span.link?.url ?? span.image).flatMap(URL.init(string:)) { piece.link = url }
        out += piece
    }
    return out
}
