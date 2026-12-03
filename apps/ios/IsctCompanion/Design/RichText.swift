import IsctCore
import SwiftUI

/// LMS text as Core read it (`RichDoc`) in native text: paragraphs, lists,
/// emphasis and links keep their shape in the app's text styles, so dark mode
/// and Dynamic Type apply. Runs of text blocks share one `Text`, so a
/// selection spans them; tables are a grid with Core's lesson marks, file
/// lists a card of file rows. A web link opens as Core decides for the course
/// (`MaterialOpening`): a file in Quick Look, a school page in its in-app
/// view, anything else in the browser; other links (mail, phone) go to the
/// system.
struct RichText: View {
    let text: LocalizedRichDoc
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
    let doc: RichDoc
    let courseId: String
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @Environment(\.openURL) private var openURL
    @State private var opening = MaterialOpening()

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space5) {
            ForEach(Array(RichPiece.pieces(of: doc).enumerated()), id: \.offset) { _, piece in
                switch piece {
                case let .text(text):
                    Text(text)
                        .foregroundStyle(Theme.ink)
                        .frame(maxWidth: .infinity, alignment: .leading)
                case let .table(rows):
                    RichTable(rows: rows)
                case let .files(files):
                    Card {
                        ForEach(Array(files.enumerated()), id: \.offset) { index, file in
                            if index > 0 { RowDivider() }
                            MaterialButton(title: file.name.isEmpty ? t("lms.file") : file.name, kind: .file, source: file.url, courseId: courseId)
                        }
                    }
                case .rule:
                    Divider()
                case let .post(title, postedAt, first):
                    if !first { Divider().padding(.top, Theme.space4) }
                    VStack(alignment: .leading, spacing: Theme.space2) {
                        Text(title.isEmpty ? t("lms.announcement") : title)
                            .font(.headline)
                            .foregroundStyle(Theme.ink)
                        if let date = Format.date(postedAt) {
                            Text("\(Format.shownDate(date)) \(Format.time(date))")
                                .font(.footnote)
                                .foregroundStyle(Theme.muted)
                        }
                    }
                }
            }
        }
        .tint(Theme.accent)
        .textSelection(.enabled)
        .environment(\.openURL, OpenURLAction { url in
            guard ["http", "https"].contains(url.scheme?.lowercased() ?? "") else { return .systemAction }
            let place = MaterialPlace(model: model, push: push, openURL: openURL)
            Task { await opening.open(courseId, url.absoluteString, title: "", at: place) }
            return .handled
        })
        .materialOpening(opening)
    }
}

/// A table as a grid: header cells muted, the row of the lesson the course
/// is at highlighted, earlier rows muted, cancelled ones struck through.
/// Wide tables scroll sideways.
private struct RichTable: View {
    let rows: [RichTableRow]

    var body: some View {
        ScrollView(.horizontal) {
            Grid(alignment: .topLeading, horizontalSpacing: Theme.space5, verticalSpacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                    if index > 0 { Divider().gridCellUnsizedAxes(.horizontal) }
                    GridRow {
                        ForEach(Array(row.cells.enumerated()), id: \.offset) { column, cell in
                            Text(RichPiece.attributed(cell.spans, base: cell.header ? .footnote.weight(.semibold) : .subheadline))
                                .foregroundStyle(cell.header || row.mark == .past || row.mark == .off ? Theme.muted : Theme.ink)
                                .strikethrough(row.mark == .off)
                                .frame(minWidth: 60, maxWidth: 280, alignment: .leading)
                                .padding(.vertical, Theme.space3)
                                .overlay(alignment: .leading) {
                                    if row.mark == .now && column == 0 {
                                        Rectangle().fill(Theme.accent).frame(width: 3).offset(x: -Theme.space4)
                                    }
                                }
                                .gridCellColumns(Int(cell.colspan))
                        }
                    }
                    .background(row.mark == .now ? Theme.accentSoft : .clear)
                }
            }
            .padding(.leading, Theme.space4)
        }
        .scrollIndicators(.hidden)
    }
}

/// What a document shows, in order: runs of text blocks merged into one
/// attributed string, and the blocks that are views of their own.
enum RichPiece {
    case text(AttributedString)
    case table([RichTableRow])
    case files([RichFile])
    case rule
    case post(title: String, postedAt: String?, first: Bool)

    static func pieces(of doc: RichDoc) -> [RichPiece] {
        var pieces: [RichPiece] = []
        var run = AttributedString()
        var previous: RichBlock?
        var posts = 0
        func close() {
            if !run.characters.isEmpty { pieces.append(.text(run)) }
            run = AttributedString()
            previous = nil
        }
        for block in doc.blocks {
            let text: AttributedString
            switch block {
            case let .paragraph(spans):
                text = attributed(spans, base: .body)
            case let .heading(level, spans):
                text = attributed(spans, base: level <= 1 ? .title3.weight(.semibold) : level == 2 ? .headline : .subheadline.weight(.semibold))
            case let .listItem(depth, number, spans):
                var marker = AttributedString(String(repeating: "\u{2003}", count: Int(depth) - 1) + (number.map { "\($0). " } ?? "•  "))
                marker.font = .body
                text = marker + attributed(spans, base: .body)
            case let .quote(spans):
                var quote = attributed(spans, base: .body.italic())
                quote.foregroundColor = Theme.muted
                text = quote
            case let .code(code):
                var mono = AttributedString(code)
                mono.font = .callout.monospaced()
                text = mono
            case .rule:
                close()
                pieces.append(.rule)
                continue
            case let .table(rows):
                close()
                pieces.append(.table(rows))
                continue
            case let .files(files):
                close()
                pieces.append(.files(files))
                continue
            case let .announcement(_, _, title, postedAt, _):
                close()
                pieces.append(.post(title: title, postedAt: postedAt, first: posts == 0))
                posts += 1
                continue
            }
            if let previous {
                let listed = { (block: RichBlock) in if case .listItem = block { true } else { false } }
                run += AttributedString(listed(previous) && listed(block) ? "\n" : "\n\n")
            }
            run += text
            previous = block
        }
        close()
        return pieces
    }

    /// Spans in the app's text style `base`, with their emphasis and links;
    /// a picture reads as a link labelled by its description.
    static func attributed(_ spans: [RichSpan], base: Font) -> AttributedString {
        var out = AttributedString()
        for span in spans {
            var text = span.text
            if span.link?.kind == .image {
                text = "\(t("lms.image")): \(text.isEmpty ? URL(string: span.link?.url ?? "")?.lastPathComponent ?? "" : text)"
            }
            var piece = AttributedString(text)
            var font = span.code ? base.monospaced() : base
            if span.bold { font = font.bold() }
            if span.italic { font = font.italic() }
            piece.font = font
            if span.underline { piece.underlineStyle = .single }
            if span.strike { piece.strikethroughStyle = .single }
            if let link = span.link, let url = URL(string: link.url) { piece.link = url }
            out += piece
        }
        return out
    }
}
