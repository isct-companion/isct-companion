import Foundation
import IsctCore

extension AppModel {
    /// Whether a print would go through now: Core verifies the student ID and
    /// tries the printer. `nil` when there is no session or the check itself
    /// failed.
    func campusPrinterState() async -> CampusPrinterState? {
        guard let session,
              case let .campusPrinterState(state)? = try? await session.campusPrinterState().value()
        else { return nil }
        return state
    }
}
