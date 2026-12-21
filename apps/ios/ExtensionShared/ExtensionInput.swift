import UIKit

/// What the share and action extensions both do: read what was shared into
/// files of their own, and bring the app forward on its inbox.
enum ExtensionInput {
    @MainActor
    static func transfer(_ context: NSExtensionContext?) async throws -> SharedInbox.Transfer? {
        let providers = (context?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
        guard !providers.isEmpty else { return nil }
        let folder = try SharedInbox.stagingFolder(for: .handIn)
        do {
            let files = try await SharedInbox.copy(providers, into: folder)
            guard !files.isEmpty else {
                try? FileManager.default.removeItem(at: folder)
                return nil
            }
            return SharedInbox.Transfer(folder: folder, files: files, choice: nil)
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw error
        }
    }

    /// Where the app opens: its hand-in inbox, or the print screen on the
    /// file the "Print via campus printer" action handed over.
    enum Destination: String {
        case inbox
        case print
    }

    /// Brings the app forward on `destination`. Extensions have no API for
    /// this (`UIApplication.open` is unavailable to them), so the URL goes to
    /// the application found up the responder chain through the Objective-C
    /// runtime. Should that ever stop working, the files still wait in the
    /// App Group for the next time the app opens; `false` says so.
    @discardableResult
    static func openApp(from start: UIResponder, to destination: Destination = .inbox) -> Bool {
        guard let scheme = Bundle.main.object(forInfoDictionaryKey: "IsctURLScheme") as? String,
            let url = URL(string: "\(scheme)://\(destination.rawValue)")
        else { return false }
        let selector = NSSelectorFromString("openURL:options:completionHandler:")
        var responder: UIResponder? = start
        while let current = responder {
            if current.isKind(of: UIApplication.self), current.responds(to: selector) {
                typealias Open = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, AnyObject?) -> Void
                let open = unsafeBitCast(current.method(for: selector), to: Open.self)
                open(current, selector, url as NSURL, NSDictionary(), nil)
                return true
            }
            responder = current.next
        }
        return false
    }
}
