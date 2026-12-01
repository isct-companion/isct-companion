import Foundation
import IsctCore

extension AppModel {
    /// Whether a print would go through now, as the print screen opens and
    /// when the person checks again: Core verifies the student ID and tries
    /// the printer. `nil` when the session is not open.
    func campusPrinterState() async -> CampusPrinterState? {
        guard let session,
              case let .campusPrinterState(state)? = try? await session.campusPrinterState().value()
        else { return nil }
        return state
    }
}
