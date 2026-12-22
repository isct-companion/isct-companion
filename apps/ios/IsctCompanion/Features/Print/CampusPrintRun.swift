import IsctCore
import Observation
import UIKit
import UserNotifications

/// Core reads the selected native document on its blocking pool.
private final class PrintSource: NativePrintSource, Sendable {
    let document: @Sendable () throws -> Data?

    init(_ document: @escaping @Sendable () throws -> Data?) { self.document = document }

    func read() -> CampusPrintDocument {
        do {
            guard let bytes = try document() else { return .unreadable }
            return .pdf(bytes: bytes)
        } catch is DocumentTooLarge {
            return .tooLarge
        } catch {
            return .unreadable
        }
    }
}

/// Presents the retained Rust operation and owns the iOS background assertion.
@MainActor
@Observable
final class CampusPrintRun {
    static let shared = CampusPrintRun()
    private(set) var state = CampusPrintProgress.idle
    private init() {}

    func refresh(_ model: AppModel) {
        state = (try? model.session?.campusPrintProgress()) ?? .idle
    }

    func acknowledge(_ model: AppModel, id: UInt64) {
        if case let .ended(ended, _, report) = state, ended == id, report.printed { ReviewPrompt.shared.accomplish() }
        try? model.session?.acknowledgeCampusPrint(id: id)
        refresh(model)
    }

    func start(_ model: AppModel, job: CampusPrintJob, document: @escaping @Sendable () throws -> Data?) -> UInt64? {
        guard let op = try? model.session?.campusPrint(source: PrintSource(document), job: job) else {
            refresh(model)
            return nil
        }
        refresh(model)
        var background = UIBackgroundTaskIdentifier.invalid
        func endBackground() {
            guard background != .invalid else { return }
            UIApplication.shared.endBackgroundTask(background)
            background = .invalid
        }
        background = UIApplication.shared.beginBackgroundTask(withName: "campus-print") { endBackground() }
        Task {
            defer { endBackground() }
            _ = try? await op.value()
            refresh(model)
            guard case let .ended(id, title, report) = state, id == op.id(),
                  UIApplication.shared.applicationState != .active,
                  await NotificationScheduler.allowed() else { return }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = Self.text(report.message)
            content.sound = .default
            try? await UNUserNotificationCenter.current().add(
                UNNotificationRequest(identifier: "campus-print", content: content, trigger: nil))
        }
        return op.id()
    }

    static func text(_ message: CampusPrintMessage) -> String {
        t(message.key, message.args.mapValues { $0 as Any })
    }
}
