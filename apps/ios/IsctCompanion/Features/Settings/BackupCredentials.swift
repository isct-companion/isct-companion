import IsctCore
import SwiftUI

/// ログイン情報: school logins in an encrypted Google Drive file, as on the
/// desktop and Android, for devices iCloud Keychain does not reach. Core
/// decides whether a password restores the backup or encrypts a new one, and
/// keeps the password only when that succeeded.
struct BackupCredentials: View {
    let failed: (String?) -> Void
    @Environment(AppModel.self) private var model
    private let length = credentialPasswordLength()
    @State private var configured = false
    /// Nil while Drive is being checked, or when it could not be reached.
    @State private var exists: Bool?
    /// Password fields show only while setting up, changing or restoring.
    @State private var editing = false
    @State private var password = ""
    @State private var confirmPassword = ""
    @State private var busy = false

    private var restoring: Bool { !configured && exists == true }
    private var showsFields: Bool { editing || restoring }
    private var matches: Bool { password == confirmPassword }
    /// A backup opens with whatever password made it, which earlier versions
    /// allowed shorter; only a new password meets the length Core requires.
    private var valid: Bool {
        let count = UInt32(password.unicodeScalars.count)
        if restoring { return count > 0 }
        return (length.min...length.max).contains(count) && !confirmPassword.isEmpty && matches
    }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(t(restoring ? "settings.backup.restoreLoginCredentials" : "settings.backup.loginCredentialSync"))
                Text(hint).font(.subheadline).foregroundStyle(Theme.muted)
            }
            if showsFields {
                SecureField(
                    t(restoring ? "settings.backup.encryptionPassword" : "settings.backup.newPassword"), text: $password)
                if !restoring {
                    SecureField(t("settings.backup.confirmPassword"), text: $confirmPassword)
                }
            }
            actions
        } header: {
            Text(t("settings.backup.loginCredentials"))
        } footer: {
            if showsFields {
                if !restoring, !confirmPassword.isEmpty, !matches {
                    Text(t("settings.backup.theTwoPasswordsDoNot")).foregroundStyle(Theme.danger)
                } else {
                    Text(t("settings.backup.encryptedWithThisPasswordBefore"))
                }
            }
        }
        .disabled(busy)
        .task {
            configured = await model.backup.credentialBackupConfigured() == true
            exists = await model.backup.credentialBackupExists()
        }
    }

    private var hint: String {
        let range: [String: Any] = ["min": Int(length.min), "max": Int(length.max)]
        if exists == nil, !configured { return t("settings.backup.checkingGoogleDrive") }
        if configured { return editing ? t("settings.backup.chooseANewPassword", range) : t("settings.extensions.on") }
        if restoring { return t("settings.backup.enterThePasswordSetOn") }
        return editing ? t("settings.backup.chooseAPassword", range) : t("settings.main.off")
    }

    private var actions: some View {
        HStack {
            if showsFields {
                if editing { Button(t("common.cancel"), action: reset) }
                Spacer()
                Button(t(restoring ? "common.restore" : configured ? "common.save" : "settings.backup.turnOn"), action: save)
                    .disabled(!valid)
            } else if configured {
                Button(t("settings.backup.changePassword")) { editing = true }
                Spacer()
                Button(t("settings.backup.turnOff"), action: turnOff)
            } else if exists != nil {
                Button(t("settings.backup.setUp")) { editing = true }
            }
        }
        .buttonStyle(.borderless)
    }

    private func reset() {
        password = ""
        confirmPassword = ""
        editing = false
    }

    private func save() {
        run("settings.backup.couldNotEnableCredentialSync") {
            try await model.backup.enableCredentialBackup(password)
            finish(configured: true, notice: "settings.backup.loginCredentialsHaveBeenSynced")
        }
    }

    private func turnOff() {
        run("settings.backup.couldNotDisableCredentialSync") {
            try await model.backup.disableCredentialBackup()
            // Only this device's password is removed; the Drive file stays unlockable.
            finish(configured: false, notice: "settings.backup.loginCredentialSyncIsDisabled")
        }
    }

    private func finish(configured: Bool, notice: String) {
        reset()
        self.configured = configured
        exists = true
        model.notices.show(t(notice))
    }

    private func run(_ failure: String, _ work: @escaping () async throws -> Void) {
        Task {
            busy = true
            failed(nil)
            do { try await work() } catch { failed(t(failure) + "\n" + AppModel.describe(error)) }
            busy = false
        }
    }
}
