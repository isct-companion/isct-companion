import Foundation
import IsctCore

extension AppModel {
    /// Whether a print would go through now: Core verifies the student ID and
    /// tries the printer. `nil` when there is no session or the check itself
    /// failed.
    func campusPrinterState() async -> CampusPrinterState? {
        guard let session else { return nil }
        return try? await session.answer { try await $0.campusPrinterState() }
    }
}
