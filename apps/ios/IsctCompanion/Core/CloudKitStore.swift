import CloudKit
import Foundation
import IsctCore

/// `NativeCloud` over the CloudKit private database. Core names the records
/// and says where they are (`cloudkitRecord`), so the Mac app reads and writes
/// the same ones, and Core knows what they hold and merges them; this only
/// moves a record's bytes and change tag. Called on Core worker threads.
final class CloudKitStore: NativeCloud, @unchecked Sendable {
    private let location = cloudkitRecord()
    private let database: CKDatabase
    private let container: CKContainer

    init() {
        container = CKContainer(identifier: location.container)
        database = container.privateCloudDatabase
    }

    /// Whether this install may open Core's iCloud container. App Store and
    /// TestFlight installs carry no embedded profile and always may. A build
    /// sideloaded with someone else's (often free) account carries that
    /// account's profile, usually without the container, and `CKContainer`
    /// traps without the entitlement; such an install backs up through
    /// Google Drive or files instead.
    static var available: Bool {
        guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
            let profile = try? Data(contentsOf: url)
        else { return true }
        // A CMS envelope around a plain property list, readable as it is.
        guard let start = profile.range(of: Data("<?xml".utf8)),
            let end = profile.range(of: Data("</plist>".utf8), in: start.lowerBound..<profile.endIndex),
            let plist = try? PropertyListSerialization.propertyList(
                from: profile[start.lowerBound..<end.upperBound], format: nil) as? [String: Any],
            let entitlements = plist["Entitlements"] as? [String: Any],
            let containers = entitlements["com.apple.developer.icloud-container-identifiers"] as? [String]
        else { return false }
        return containers.contains(cloudkitRecord().container)
    }

    /// iCloud has no token to forget; the account belongs to the device.
    func disconnect(provider: CloudProvider) throws {}

    func read(provider: CloudProvider, name: String) async throws -> CloudObject? {
        try await translated {
            try await requireAccount()
            guard let record = try await fetch(name) else { return nil }
            guard let asset = record[location.assetKey] as? CKAsset, let url = asset.fileURL else {
                throw SdkError(.cloudFormat, "iCloud backup record has no payload.")
            }
            return CloudObject(bytes: try onDisk { try Data(contentsOf: url) }, tag: record.recordChangeTag ?? "")
        }
    }

    func write(provider: CloudProvider, name: String, bytes: Data, expected: String?) async throws {
        try await translated {
            try await requireAccount()
            let current = try await fetch(name)
            // `expected` is nil only when no record existed at the read.
            guard current?.recordChangeTag == expected else {
                throw SdkError(.conflict, "iCloud backup changed since it was read.")
            }
            let record = current ?? CKRecord(
                recordType: location.recordType, recordID: CKRecord.ID(recordName: name))
            let file = FileManager.default.temporaryDirectory
                .appendingPathComponent("isct-companion-\(UUID().uuidString)")
            try onDisk {
                try bytes.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            }
            defer { try? FileManager.default.removeItem(at: file) }
            record[location.assetKey] = CKAsset(fileURL: file)
            // `save` keeps CloudKit's if-unchanged policy: a writer that slipped
            // in after the fetch makes it fail with `serverRecordChanged`.
            _ = try await database.save(record)
        }
    }

    private func fetch(_ name: String) async throws -> CKRecord? {
        do {
            return try await database.record(for: CKRecord.ID(recordName: name))
        } catch let error as CKError where error.code == .unknownItem {
            return nil
        }
    }

    private func requireAccount() async throws {
        switch try await container.accountStatus() {
        case .available:
            return
        case .noAccount:
            throw SdkError(.icloudSignedOut, "No iCloud account.")
        case .restricted:
            throw SdkError(.icloudRestricted, "iCloud access is restricted on this device.")
        case .temporarilyUnavailable:
            throw SdkError(.unavailable, "iCloud is temporarily unavailable.")
        default:
            throw SdkError(.unavailable, "iCloud account status could not be determined.")
        }
    }

    /// CloudKit's errors as codes. A lost conditional save is a conflict Core
    /// retries after a re-read.
    private func translated<T>(_ body: () async throws -> T) async throws -> T {
        do {
            return try await body()
        } catch let error as SdkError {
            throw error
        } catch let error as CKError {
            let code: ErrorCode = switch error.code {
            case .serverRecordChanged: .conflict
            case .notAuthenticated: .icloudSignedOut
            case .networkUnavailable, .networkFailure: .network
            default: .unavailable
            }
            throw SdkError(code, error.localizedDescription)
        }
    }

    /// The asset's file on this device, which CloudKit reads and writes.
    private func onDisk<T>(_ work: () throws -> T) throws -> T {
        do { return try work() } catch { throw SdkError(.storage, error.localizedDescription) }
    }
}
