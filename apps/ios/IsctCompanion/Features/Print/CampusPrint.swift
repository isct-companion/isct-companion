import Foundation
import IsctCore
import PDFKit
import SwiftUI
import UIKit

/// A file to open the print screen on: one a reader shows, or one the
/// "Print via campus printer" action handed over (`transfer`, discarded
/// when the screen closes).
final class CampusPrintRequest: Identifiable, Sendable {
    let id = UUID()
    let url: URL
    let name: String
    private let transfer: SharedInbox.Transfer?
    private let scoped: Bool

    init(url: URL, name: String, transfer: SharedInbox.Transfer? = nil, scoped: Bool = false) {
        self.url = url
        self.name = name
        self.transfer = transfer
        self.scoped = scoped && url.startAccessingSecurityScopedResource()
    }

    deinit {
        if scoped { url.stopAccessingSecurityScopedResource() }
        transfer?.discard()
    }

    /// The print the action handed over, if one waits.
    static func shared() -> CampusPrintRequest? {
        guard let transfer = SharedInbox.take(from: .print) else { return nil }
        guard let file = transfer.files.first else {
            transfer.discard()
            return nil
        }
        return CampusPrintRequest(url: file.url(in: transfer.folder), name: file.name, transfer: transfer)
    }
}

extension EnvironmentValues {
    /// Opens the print screen on a file and its name for the person: a
    /// reader's print button.
    @Entry var openCampusPrint: (CampusPrintRequest) -> Void = { _ in }
}

/// The shared or opened file as the print screen reads it. `pages` is 0
/// when a PDF's pages cannot be counted (one locked with a password): it
/// prints whole.
struct PrintDocument {
    enum Kind {
        case pdf(PDFDocument?)
        case image(UIImage)
    }

    let request: CampusPrintRequest
    var name: String { request.name }
    var url: URL { request.url }
    let kind: Kind
    let pages: Int

    var isPDF: Bool {
        if case .pdf = kind { return true }
        return false
    }

    /// A PDF or a picture; `nil` for anything else.
    static func load(_ request: CampusPrintRequest) -> PrintDocument? {
        let url = request.url
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let head = try? handle.read(upToCount: 1024) else { return nil }
        if head.range(of: Data("%PDF-".utf8)) != nil {
            let pdf = PDFDocument(url: url)
            let pages = (pdf?.isLocked ?? true) ? 0 : (pdf?.pageCount ?? 0)
            return PrintDocument(request: request, kind: .pdf(pages > 0 ? pdf : nil), pages: pages)
        }
        guard let image = UIImage(contentsOfFile: url.path) else { return nil }
        return PrintDocument(request: request, kind: .image(image), pages: 1)
    }
}

/// How a picture is put on its page: the paper, which way the page lies,
/// and how many quarter turns clockwise the person gave the picture.
struct ImageLayout: Equatable {
    var portrait: CGSize
    var landscape: Bool
    var turns: Int

    /// The page in points.
    var page: CGSize {
        landscape ? CGSize(width: portrait.height, height: portrait.width) : portrait
    }

    /// The picture upright, then turned.
    static func turned(_ image: UIImage, _ turns: Int) -> UIImage {
        let quarter = ((turns % 4) + 4) % 4
        let upright = image.size
        let size = quarter % 2 == 0 ? upright : CGSize(width: upright.height, height: upright.width)
        let format = UIGraphicsImageRendererFormat()
        format.scale = image.scale
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            let canvas = context.cgContext
            canvas.translateBy(x: size.width / 2, y: size.height / 2)
            canvas.rotate(by: CGFloat(quarter) * .pi / 2)
            image.draw(in: CGRect(x: -upright.width / 2, y: -upright.height / 2, width: upright.width, height: upright.height))
        }
    }

    /// `size` scaled to fit inside `page` less `margin` on every side,
    /// centred.
    static func fit(_ size: CGSize, in page: CGSize, margin: CGFloat) -> CGRect {
        let room = CGSize(width: max(page.width - 2 * margin, 1), height: max(page.height - 2 * margin, 1))
        let scale = min(room.width / max(size.width, 1), room.height / max(size.height, 1))
        let drawn = CGSize(width: size.width * scale, height: size.height * scale)
        return CGRect(x: (page.width - drawn.width) / 2, y: (page.height - drawn.height) / 2, width: drawn.width, height: drawn.height)
    }
}

/// A document larger than Core takes (`maxDocumentBytes`): not read whole,
/// and not sent.
struct DocumentTooLarge: Error {}

extension PrintDocument {
    /// Whether the file is larger than Core takes, by its size on disk.
    func tooLarge(_ limit: UInt64) -> Bool {
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize else { return false }
        return UInt64(size) > limit
    }

    /// The bytes to send: a PDF as it is, read at most one byte past
    /// `limit` so a larger one is refused without being read whole; a
    /// picture as `layout` puts it, as large as fits inside the printer's
    /// margin and centred on one page.
    func bytes(_ layout: ImageLayout, marginMils: Int32, limit: UInt64) throws -> Data? {
        switch kind {
        case .pdf:
            guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
            defer { try? handle.close() }
            guard let data = try? handle.read(upToCount: Int(clamping: limit) + 1) else { return nil }
            if UInt64(data.count) > limit { throw DocumentTooLarge() }
            return data
        case let .image(image):
            let picture = ImageLayout.turned(image, layout.turns)
            let page = CGRect(origin: .zero, size: layout.page)
            let margin = CGFloat(marginMils) * 72 / 1000
            return UIGraphicsPDFRenderer(bounds: page).pdfData { context in
                context.beginPage()
                picture.draw(in: ImageLayout.fit(picture.size, in: page.size, margin: margin))
            }
        }
    }
}
