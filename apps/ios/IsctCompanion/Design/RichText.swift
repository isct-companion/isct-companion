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
                            Text(attributed(cell.spans, base: cell.header ? .footnote.weight(.semibold) : .subheadline))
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
/// a picture reads as a link labelled by its description.
private func attributed(_ spans: [RichSpan], base: Font) -> AttributedString {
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
