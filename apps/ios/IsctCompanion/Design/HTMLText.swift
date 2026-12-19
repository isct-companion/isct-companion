import IsctCore
import SwiftUI
import UIKit

/// LMS text (Core's sanitized `bodyHtml`) as native text: paragraphs, lists,
/// emphasis and links keep their shape; colours follow the app, so dark mode
/// and Dynamic Type apply. A web link opens as Core decides for the course
/// (`MaterialOpening`): a file in Quick Look, a school page in its in-app
/// view, anything else in the browser; other links (mail, phone) go to the
/// system. Core cuts the text at its pictures (`lmsBlocks`), which stand
/// between its pieces (`LMSPicture`).
///
/// The text is there on first layout, so a card never grows under an
/// animation: screens warm `HTMLCache` ahead of showing it. A miss renders
/// after the view update, never inside it: WebKit's HTML import spins the run
/// loop, and doing that while SwiftUI is updating its graph corrupts it (the
/// layout crashes seen on iPadOS 26 when an assignment page opened).
struct HTMLText: View {
    let html: String
    let courseId: String
    var originalHTML: String? = nil
    @State private var original = false
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @Environment(\.openURL) private var openURL
    @State private var rendered: [HTMLPiece]?
    @State private var opening = MaterialOpening()

    var body: some View {
        let html = original ? originalHTML ?? self.html : self.html
        VStack(alignment: .leading, spacing: Theme.space4) {
            if originalHTML != nil {
                Button(t(original ? "lms.usePreferredLanguage" : "lms.showOriginal")) { original.toggle() }
                    .font(.subheadline.weight(.semibold))
            }
            ForEach(Array((rendered ?? HTMLCache.cached(html) ?? []).enumerated()), id: \.offset) { _, piece in
                switch piece {
                case let .text(text):
                    Text(text)
                        .font(.body)
                        .foregroundStyle(Theme.ink)
                        .tint(Theme.accent)
                        .textSelection(.enabled)
                case let .picture(picture):
                    LMSPicture(picture: picture, courseId: courseId).id(picture.source)
                }
            }
        }
        .environment(\.openURL, OpenURLAction { url in
            guard ["http", "https"].contains(url.scheme?.lowercased() ?? "") else { return .systemAction }
            let place = MaterialPlace(model: model, push: push, openURL: openURL)
            Task { await opening.open(courseId, url.absoluteString, title: "", at: place) }
            return .handled
        })
        .task(id: html) {
            rendered = nil
            guard HTMLCache.cached(html) == nil else { return }
            // Out of the update that showed the view, then render.
            await Task.yield()
            rendered = HTMLCache.pieces(html)
        }
        .materialOpening(opening)
    }

    /// WebKit's HTML import runs on the main thread; the body's own colours
    /// and fonts are dropped so the app's text style applies. Core marks the
    /// current row of a lesson schedule table and the cancelled ones.
    @MainActor
    static func render(_ html: String) -> AttributedString {
        let styled = "<style>body{font-family:-apple-system;font-size:16px}"
            + "tr.lmsRowNow{font-weight:600}tr.lmsRowOff{text-decoration:line-through}</style>" + html
        guard let data = styled.data(using: .utf8),
            let imported = try? NSMutableAttributedString(
                data: data,
                options: [.documentType: NSAttributedString.DocumentType.html, .characterEncoding: String.Encoding.utf8.rawValue],
                documentAttributes: nil)
        else { return AttributedString(html) }
        let whole = NSRange(location: 0, length: imported.length)
        imported.removeAttribute(.foregroundColor, range: whole)
        imported.removeAttribute(.backgroundColor, range: whole)
        // HTML import ends with a paragraph break the text does not need, and
        // empty leading blocks (`<div></div>`, `<p><br></p>`) would pad the
        // card's top.
        while let last = imported.string.unicodeScalars.last, CharacterSet.whitespacesAndNewlines.contains(last) {
            imported.deleteCharacters(in: NSRange(location: imported.length - 1, length: 1))
        }
        while let first = imported.string.unicodeScalars.first, CharacterSet.whitespacesAndNewlines.contains(first) {
            imported.deleteCharacters(in: NSRange(location: 0, length: 1))
        }
        return (try? AttributedString(imported, including: \.uiKit)) ?? AttributedString(imported.string)
    }
}

/// LMS text as it is drawn: rendered text and the pictures between.
enum HTMLPiece {
    case text(AttributedString)
    case picture(LMSPicture.Source)
}

/// Rendered LMS text by its HTML. `NSCache` drops entries under memory
/// pressure; a dropped one renders again when next shown.
@MainActor
enum HTMLCache {
    private final class Entry {
        let pieces: [HTMLPiece]
        init(_ pieces: [HTMLPiece]) { self.pieces = pieces }
    }

    private static let entries: NSCache<NSString, Entry> = {
        let cache = NSCache<NSString, Entry>()
        cache.countLimit = 300
        return cache
    }()

    /// The rendered text if it is already cached; never renders.
    static func cached(_ html: String) -> [HTMLPiece]? {
        entries.object(forKey: html as NSString)?.pieces
    }

    /// Renders on a miss, so call it outside a view update (a task, an action).
    static func pieces(_ html: String) -> [HTMLPiece] {
        if let hit = cached(html) { return hit }
        let blocks = (try? lmsBlocks(html: html)) ?? []
        let pieces = blocks.map { block -> HTMLPiece in
            switch block {
            case let .text(html):
                .text(HTMLText.render(html))
            case let .picture(source, opens, name, width, height):
                .picture(.init(source: source, opens: opens, name: name, width: width.map { CGFloat($0) }, height: height.map { CGFloat($0) }))
            }
        }
        entries.setObject(Entry(pieces), forKey: html as NSString)
        return pieces
    }

    /// Renders ahead of display, outside any view update.
    static func warm(_ htmls: some Sequence<String>) {
        for html in htmls where !html.isEmpty { _ = pieces(html) }
    }
}
