import IsctCore
import SwiftUI

/// ログイン情報: school logins in an encrypted Google Drive file, as on the
/// desktop and Android, for devices iCloud Keychain does not reach. Core
/// decides what a password does and keeps it only when that succeeded; this
/// shows the state Core reads back.
struct BackupCredentials: View {
    @Environment(AppModel.self) private var model
    private let length = credentialPasswordLength()
    /// Nil while Drive is being checked, or when it could not be reached.
    @State private var state: CredentialBackupState?
    /// Password fields show only while setting up, changing or restoring.
    @State private var editing = false
    @State private var current = ""
    @State private var password = ""
    @State private var confirmPassword = ""
    @State private var busy = false
    @State private var saved = SavedSecretAccess(.backupPassword)
    @Environment(\.scenePhase) private var scenePhase

    private var restoring: Bool { state == .locked }
    private var changing: Bool { editing && state == .on }
    private var showsFields: Bool { editing || restoring }
    private var matches: Bool { password == confirmPassword }
    /// A backup opens with whatever password made it, which earlier versions
    /// allowed shorter; only a new password meets the length Core requires.
    private var valid: Bool {
        let count = UInt32(password.unicodeScalars.count)
        if restoring { return count > 0 }
        return (length.min...length.max).contains(count) && !confirmPassword.isEmpty && matches
            && (!changing || !current.isEmpty)
    }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(t(restoring ? "settings.backup.restoreLoginCredentials" : "settings.backup.loginCredentialSync"))
                Text(hint).font(.subheadline).foregroundStyle(Theme.muted)
            }
            if showsFields {
                if changing { SecretField(t("settings.backup.currentPassword"), text: $current) }
                SecretField(
                    t(restoring ? "settings.backup.encryptionPassword" : "settings.backup.newPassword"), text: $password)
                if !restoring {
                    SecretField(t("settings.backup.confirmPassword"), text: $confirmPassword)
                }
            }
            if state == .on, !editing { savedPassword }
            if state != nil { actions }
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
        .hidesSecrets(saved)
        .task { state = await model.backup.credentialBackupState() }
    }

    private var hint: String {
        let range: [String: Any] = ["min": Int(length.min), "max": Int(length.max)]
        switch state {
        case nil: return t("settings.backup.checkingGoogleDrive")
        case .locked: return t("settings.backup.enterThePasswordSetOn")
        case .on: return editing ? t("settings.backup.chooseANewPassword", range) : t("settings.extensions.on")
        case .off: return editing ? t("settings.backup.chooseAPassword", range) : t("settings.main.off")
        }
    }

    /// What another device asks for before it opens the copy.
    private var savedPassword: some View {
        HStack(spacing: Theme.space6) {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(t("settings.backup.encryptionPassword"))
                Text(scenePhase == .active ? saved.value ?? "••••••••" : "••••••••")
                    .font(.subheadline)
                    .foregroundStyle(Theme.muted)
                    .privacySensitive()
            }
            Spacer(minLength: 0)
            RevealButton(shown: saved.value != nil) {
                if saved.value == nil { saved.show(model) } else { saved.hide() }
            }
            SecretCopyButton(copied: saved.copied) { saved.copy(model) }
        }
        .disabled(saved.busy)
    }

    private var actions: some View {
        HStack(spacing: Theme.space8) {
            if showsFields {
                // A forgotten password is a reason to delete.
                if restoring { deleteButton } else { Button(t("common.cancel"), action: reset) }
                Spacer()
                Button(t(restoring ? "common.restore" : changing ? "common.save" : "settings.backup.turnOn"), action: save)
                    .disabled(!valid)
            } else if state == .on {
                Button(t("settings.backup.changePassword")) { editing = true }
                Spacer()
                Button(t("settings.backup.turnOff"), action: turnOff)
                deleteButton
            } else {
                Button(t("settings.backup.setUp")) { editing = true }
            }
        }
        .buttonStyle(.borderless)
    }

    private var deleteButton: some View {
        Button(t("common.delete"), role: .destructive) {
            model.notices.confirm(
                title: t("settings.backup.deleteCredentialsConfirm"), action: t("common.delete"), destructive: true
            ) {
                run("settings.backup.loginCredentialsAreDeleted") { try await model.backup.deleteCredentialBackup() }
            }
        }
    }

    private func reset() {
        saved.hide()
        current = ""
        password = ""
        confirmPassword = ""
        editing = false
    }

    private func save() {
        if changing {
            run("settings.backup.passwordChanged") {
                try await model.backup.changeCredentialBackupPassword(current, password)
            }
        } else {
            run("settings.backup.loginCredentialsHaveBeenSynced") {
                try await model.backup.enableCredentialBackup(password)
            }
        }
    }

    /// Only this device's password is removed; the Drive file stays unlockable.
    private func turnOff() {
        run("settings.backup.loginCredentialSyncIsDisabled") { try await model.backup.disableCredentialBackup() }
    }

    /// Another device may have changed the password or deleted the copy, so
    /// the state is read back after a failure too.
    private func run(_ done: String, _ work: @escaping () async throws -> Void) {
        Task {
            busy = true
            if await model.notices.attempt(work) {
                reset()
                model.notices.show(t(done))
            }
            if let next = await model.backup.credentialBackupState() {
                if next != state { reset() }
                state = next
            }
            busy = false
        }
    }
}
