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

    /// Posted when the action brings the app forward on a file it handed
    /// over (`isctcompanion://print`), which may come while the app is
    /// already in front, so no change of phase would take it.
    static let handedOver = Notification.Name("app.isctcompanion.print.handedOver")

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
        guard let capabilities = try? campusPrinterCapabilities(),
              let head = try? handle.read(upToCount: Int(capabilities.pdfHeaderBytes)),
              let isPDF = try? campusPrintIsPdf(header: head) else { return nil }
        if isPDF {
            let pdf = PDFDocument(url: url)
            let pages = (pdf?.isLocked ?? true) ? 0 : (pdf?.pageCount ?? 0)
            return PrintDocument(request: request, kind: .pdf(pages > 0 ? pdf : nil), pages: pages)
        }
        guard let image = UIImage(contentsOfFile: url.path) else { return nil }
        return PrintDocument(request: request, kind: .image(image), pages: 1)
    }
}

extension CampusPrintImageLayout {
    var page: CGRect {
        CGRect(x: 0, y: 0, width: CGFloat(pageWidth), height: CGFloat(pageHeight))
    }

    var picture: CGRect { page.insetBy(dx: insetX, dy: insetY) }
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
    func bytes(_ layout: CampusPrintImageLayout?, turns: Int, limit: UInt64) throws -> Data? {
        switch kind {
        case .pdf:
            guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
            defer { try? handle.close() }
            guard let data = try? handle.read(upToCount: Int(clamping: limit) + 1) else { return nil }
            if UInt64(data.count) > limit { throw DocumentTooLarge() }
            return data
        case let .image(image):
            guard let layout else { return nil }
            let rect = layout.picture
            let size = turns.isMultiple(of: 2) ? rect.size : CGSize(width: rect.height, height: rect.width)
            let pdf = UIGraphicsPDFRenderer(bounds: layout.page).pdfData { context in
                context.beginPage()
                let canvas = context.cgContext
                canvas.translateBy(x: rect.midX, y: rect.midY)
                canvas.rotate(by: CGFloat(turns) * .pi / 2)
                image.draw(in: CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height))
            }
            if UInt64(pdf.count) > limit { throw DocumentTooLarge() }
            return pdf
        }
    }
}
