import IsctCore
import LocalAuthentication

/// The system's check that the phone's owner is there, in front of every
/// saved secret Core reads out: Face ID or Touch ID, or the passcode instead.
final class OwnerCheck: NativeOwnerCheck, @unchecked Sendable {
    func verify() async throws -> OwnerCheckAnswer {
        do {
            let confirmed = try await LAContext().evaluatePolicy(
                .deviceOwnerAuthentication, localizedReason: t("settings.secrets.promptTitle"))
            return confirmed ? .confirmed : .failed(detail: "not confirmed")
        } catch let error as LAError {
            switch error.code {
            case .userCancel, .systemCancel, .appCancel: return .cancelled
            case .passcodeNotSet: return .noDeviceLock
            default: return .failed(detail: "LAError \(error.code.rawValue)")
            }
        }
    }
}
