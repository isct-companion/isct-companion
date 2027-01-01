import Foundation
import IsctCore
import Observation

/// The cloud journal and the backup operations that update it.
@MainActor
@Observable
final class CloudBackup {
    private let clockWarning: @MainActor () -> Void
    private(set) var state: SyncState? {
        didSet {
            if state?.clockSkew == true && oldValue?.clockSkew != true { clockWarning() }
        }
    }
    private let session: @MainActor () -> Session?
    private let refreshWorkspace: @MainActor () async -> Void

    init(
        clockWarning: @escaping @MainActor () -> Void,
        session: @escaping @MainActor () -> Session?,
        refreshWorkspace: @escaping @MainActor () async -> Void
    ) {
        self.clockWarning = clockWarning
        self.session = session
        self.refreshWorkspace = refreshWorkspace
    }

    func refresh() async {
        guard let session = session() else { return }
        if let snapshot = try? await session.answer({ try await $0.cloudState() }) {
            state = snapshot
        }
    }

    /// Turning Drive on first shows Google's sign-in; Core keeps it off with
    /// the reason if the sign-in fails.
    func setEnabled(_ provider: CloudProvider, _ enabled: Bool) async throws {
        try await cloudOperation { try await $0.setCloudEnabled(provider: provider, enabled: enabled) }
    }

    func setAutomatic(_ automatic: Bool) async throws {
        try await cloudOperation { try await $0.setCloudAutomatic(enabled: automatic) }
    }

    func sync(_ direction: Direction) async throws {
        try await cloudOperation { try await $0.syncCloud(direction: direction) }
        await refreshWorkspace()
    }

    /// What restoring the cloud version would change here.
    func previewRestore(_ id: String) async throws -> RestorePreview? {
        guard let session = session() else { throw SdkError.closed }
        return try await session.answer { try await $0.previewCloudRestore(id: id) }
    }

    /// Restores a cloud version or a local recovery file, on every connected device.
    func restore(_ id: String) async throws {
        guard let session = session() else { throw SdkError.closed }
        _ = try await session.answer { try await $0.restoreCloud(id: id) }
        await refresh()
        await refreshWorkspace()
    }

    /// The current workspace as a backup file (the desktop's Export).
    func export() async throws -> String? {
        guard let session = session() else { throw SdkError.closed }
        return try await session.answer { try await $0.exportBackup() }
    }

    /// The school-login backup in Drive, as Core reads it; nil without a
    /// session or when Drive cannot be reached.
    func credentialBackupState() async -> CredentialBackupState? {
        guard let session = session() else { return nil }
        return try? await session.answer { try await $0.credentialBackupState() }
    }

    /// Core restores the Drive copy with `password`; without one it encrypts
    /// this device's logins under it. Throws Core's reason (a wrong password,
    /// a short new one).
    func enableCredentialBackup(_ password: String) async throws {
        guard let session = session() else { throw SdkError.closed }
        _ = try await session.answer { try await $0.enableCredentialBackup(password: password) }
    }

    /// Encrypts the Drive copy again under `new`, once `current` opened it.
    func changeCredentialBackupPassword(_ current: String, _ new: String) async throws {
        guard let session = session() else { throw SdkError.closed }
        _ = try await session.answer { try await $0.changeCredentialBackupPassword(current: current, new: new) }
    }

    /// Deletes the Drive copy, which turns the sync off on every device.
    func deleteCredentialBackup() async throws {
        guard let session = session() else { throw SdkError.closed }
        _ = try await session.answer { try await $0.deleteCredentialBackup() }
    }

    /// Forgets this device's password; the Drive file stays for other devices.
    func disableCredentialBackup() async throws {
        guard let session = session() else { throw SdkError.closed }
        _ = try await session.answer { try await $0.disableCredentialBackup() }
    }

    /// Imports a backup file from this or another device; Core saves a recovery
    /// file first and publishes the import to iCloud like any restore.
    func importBackup(_ data: Data) async throws {
        guard let session = session() else { return }
        // Core validates the document and rejects anything that is not a backup.
        _ = try await session.answer { try await $0.importBackup(document: String(decoding: data, as: UTF8.self)) }
        await refresh()
        await refreshWorkspace()
    }

    private func cloudOperation(
        _ change: @escaping @MainActor @Sendable (Session) async throws -> SyncState
    ) async throws {
        guard let session = session() else { throw SdkError.closed }
        do {
            state = try await session.answer(change)
        } catch {
            // A refused switch goes back to what Core kept.
            await refresh()
            throw error
        }
    }

    /// After a full reset, as the desktop's: iCloud on again, then its copy pulled.
    func restoreAfterReset() async throws {
        guard let session = session() else { return }
        _ = try await session.answer { try await $0.setCloudEnabled(provider: .icloud, enabled: true) }
        _ = try await session.answer { try await $0.syncCloud(direction: .pull) }
        await refresh()
        await refreshWorkspace()
    }
}
