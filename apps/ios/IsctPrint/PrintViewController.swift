import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Receives one document while the provider's grant is live, then brings
/// the app forward on its print screen, as "Hand in assignment" brings it
/// forward on its inbox. Should the app not open, the file waits in the App
/// Group and the sheet says to open the app.
final class PrintViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let items = extensionContext?.inputItems as? [NSExtensionItem]
        let provider = items?.first?.attachments?.first
        let host = UIHostingController(rootView: PrintHandoff(provider: provider, openApp: { [weak self] in
            // On screen by now, so the responder chain reaches the application.
            guard let self else { return false }
            return ExtensionInput.openApp(from: self, to: .print)
        }) { [weak self] in
            self?.extensionContext?.completeRequest(returningItems: nil)
        })
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
    }
}

private struct PrintHandoff: View {
    let provider: NSItemProvider?
    let openApp: () -> Bool
    let finish: () -> Void
    @State private var message: String?

    var body: some View {
        NavigationStack {
            Group {
                if let message { Text(message).padding() } else { ProgressView() }
            }
            .navigationTitle(t("tools.campusPrinter.campusPrinter"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.done"), action: finish).disabled(message == nil)
                }
            }
        }
        .task {
            guard message == nil else { return }
            do {
                guard let provider, let type = provider.registeredTypeIdentifiers.compactMap(UTType.init).first(where: {
                    $0.conforms(to: .pdf) || $0.conforms(to: .image)
                }) else {
                    message = t("campusPrint.screen.otherFiles")
                    return
                }
                guard let resource = Bundle.main.url(forResource: "max-document-mib", withExtension: "json") else {
                    throw CocoaError(.fileNoSuchFile)
                }
                let limitMiB = try JSONDecoder().decode(Int.self, from: Data(contentsOf: resource))
                do {
                    let transfer = try await stage(provider, type: type, limit: limitMiB * 1024 * 1024)
                    defer { transfer.discard() }
                    try Task.checkCancellation()
                    try SharedInbox.publish(transfer, choice: nil, to: .print)
                    if openApp() {
                        finish()
                        return
                    }
                    message = t("campusPrint.handoff.saved")
                } catch CocoaError.fileReadTooLarge {
                    message = t("campusPrint.notice.tooLarge", ["megabytes": limitMiB])
                }
            } catch {
                message = t("campusPrint.window.couldNotReadTheFile")
            }
        }
    }

    private func stage(_ provider: NSItemProvider, type: UTType, limit: Int) async throws -> SharedInbox.Transfer {
        let name = provider.suggestedName
        return try await withCheckedThrowingContinuation { continuation in
            provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
                continuation.resume(with: Result {
                    guard let url, let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize else {
                        throw error ?? CocoaError(.fileReadUnknown)
                    }
                    guard size <= limit else { throw CocoaError(.fileReadTooLarge) }
                    let folder = try SharedInbox.stagingFolder(for: .print)
                    do {
                        let file = try SharedInbox.store(url, suggested: name, type: type, into: folder)
                        return SharedInbox.Transfer(folder: folder, files: [file], choice: nil)
                    } catch {
                        try? FileManager.default.removeItem(at: folder)
                        throw error
                    }
                })
            }
        }
    }
}
