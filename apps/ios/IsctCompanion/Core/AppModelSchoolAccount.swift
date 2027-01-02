import Foundation
import IsctCore

extension AppModel {
    /// "Connect": Core signs in with the entered details and keeps
    /// them only when the school accepted them (`.connected`); any other
    /// outcome saved nothing.
    func connect(_ profile: SchoolAuthProfile, _ credentials: SchoolCredentials) async throws -> SchoolConnectOutcome? {
        guard let session else { return nil }
        let outcome = try await session.answer { try await $0.connectSchool(profile: profile, credentials: credentials) }
        await refreshAccounts()
        return outcome
    }

    /// Retry: Core reads the synced credentials again and makes one sign-in
    /// attempt now. The credentials stay as they are.
    func retrySchool(_ profile: SchoolAuthProfile) async throws {
        guard let session else { return }
        apply(try await session.answer { try await $0.retrySchool(profile: profile) })
        await refreshAccounts()
    }

    func schoolOtpCode() async throws -> SchoolOtpCode? {
        guard let session else { return nil }
        return try await session.answer { try await $0.schoolOtpCode() }
    }

    /// A saved secret in plain text, once the phone confirmed its owner
    /// (`OwnerCheck`); throws `.cancelled` when the prompt was closed.
    func readSavedSecret(_ secret: SavedSecret) async throws -> String {
        guard let session else { throw CancellationError() }
        return try await session.answer { try await $0.readSavedSecret(secret: secret) }
    }

    /// Starts a live Matrix scan; its ten-second budget starts now.
    func beginMatrixCamera() throws -> MatrixCameraSession {
        guard let session else { throw SdkError.closed }
        return try session.beginMatrixCamera()
    }

    /// Returns once Core has stopped the account's reads and removed its
    /// sign-in, the web views' school cookies included.
    /// Throws when signing out did not finish: the account stays saved, and
    /// signing out again redoes every step.
    func deleteCredentials(_ profile: SchoolAuthProfile) async throws {
        guard let session else { return }
        do {
            _ = try await session.answer { try await $0.deleteCredentials(profile: profile) }
        } catch {
            await refreshAccounts()
            throw error
        }
        await refreshAccounts()
    }
}
