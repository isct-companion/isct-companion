import IsctCore
import SwiftUI
import UIKit

/// Sign in, change or forget a school account. The password goes straight to
/// Core, which signs in with it and stores it in the Keychain only once the
/// school accepted it. While the account is stuck, the page says why and
/// offers Core's Retry.
struct AccountScreen: View {
    let profile: SchoolAuthProfile
    let name: String
    @Environment(AppModel.self) private var model
    @Environment(WebRouter.self) private var web
    @Environment(Navigator.self) private var navigator
    @Environment(\.dismiss) private var dismiss
    @State private var username = ""
    @State private var password = ""
    @State private var otpSecret = ""
    @State private var matrix = ""
    @State private var saving = false
    @State private var retrying = false
    @State private var removing = false
    @State private var error: String?
    /// What the last Connect did, shown until the next one.
    @State private var outcome: SchoolConnectOutcome?
    @State private var savedPassword: SavedSecretAccess
    @State private var savedMatrix = SavedSecretAccess(.matrix)

    init(profile: SchoolAuthProfile, name: String) {
        self.profile = profile
        self.name = name
        _savedPassword = State(initialValue: SavedSecretAccess(profile == .science ? .sciencePassword : .tokyoTechPassword))
    }

    private var summary: CredentialSummary? {
        profile == .science ? model.credentials?.science : model.credentials?.tokyoTech
    }

    private var session: SchoolProfileSession? { model.profileSession(profile) }

    /// The states that wait for the person or for Core's next try, where
    /// Retry makes one attempt now with the synced credentials.

    var body: some View {
        Form {
            Group {
                // Saved logins reach other Apple devices by iCloud Keychain on
                // their own, so only someone about to type them is told.
                if model.credentials != nil, summary?.saved != true {
                    Section { SyncPrompt { navigator.push(SettingsRoute.backup) } }
                }
                Section {
                    TextField(t("settings.schoolAccounts.id"), text: $username)
                        .textContentType(.username)
                        .keyboardType(.asciiCapable)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    SecretField(
                        summary?.saved == true ? t("settings.main.passwordEnterOnlyToChange") : t("settings.main.password"),
                        text: $password, saved: summary?.saved == true ? savedPassword : nil)
                        .textContentType(.password)
                } footer: {
                    Text(t("settings.main.thePasswordIsSavedIn"))
                }
                // Pasted keys, not passwords: a second secure field makes AutoFill
                // read the form as a sign-up and offer new credentials instead of
                // the saved login. They stay out of screenshots and the app switcher.
                if profile == .science {
                    // Its own sections: the OTP state, and the import paths
                    // while no setup is saved or read.
                    OtpImportField(
                        saved: summary?.hasOtp == true,
                        verifiedAccount: summary?.saved == true,
                        canShowCode: session?.signOutPending != true,
                        setup: $otpSecret,
                        openSetup: {
                            web.showOtpSetup(username: username)
                            navigator.tab = .web
                        }
                    )
                } else {
                    MatrixImportSection(saved: summary?.hasMatrix == true ? savedMatrix : nil, matrix: $matrix)
                }
                if let error {
                    Section { Text(error).foregroundStyle(Theme.danger) }
                } else if let outcome {
                    connectOutcome(outcome)
                } else if !saving, let session, !session.presentation.recovery.isEmpty {
                    status(session)
                }
                if let maintenance = session?.maintenance {
                    Section { Text(SchoolSessionText.maintenance(maintenance, profile: profile)).foregroundStyle(Theme.warn) }
                }
                Section {
                    Button {
                        Task { await save() }
                    } label: {
                        if saving { ProgressView() } else { Text(t("settings.main.saveAndConnect")) }
                    }
                    .disabled(saving || session?.signOutPending == true || username.isEmpty
                        || (password.isEmpty && !(summary?.saved == true && changed)))
                }
                if summary?.saved == true || session?.presentation.recovery.contains(.finishSignOut) == true {
                    Section {
                        // Core first stops the account's reads, so this can take a moment.
                        // Removing cannot be taken back, so it asks once more.
                        Button(role: .destructive) {
                            model.notices.confirm(title: removeLabel, action: removeLabel, destructive: true) { remove() }
                        } label: {
                            if removing { ProgressView() } else { Text(removeLabel) }
                        }
                        .disabled(removing)
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        // The update prompt and other automatic messages never cover the form
        // while the person signs in.
        .appNoticeFlow()
        .hidesSecrets(savedPassword, savedMatrix)
        .onAppear { if username.isEmpty { username = summary?.username ?? "" } }
        .onChange(of: summary?.username) { _, owner in
            if username.isEmpty { username = owner ?? "" }
        }
    }

    private var removeLabel: String {
        t(session?.presentation.recovery.contains(.finishSignOut) == true ? "settings.schoolAccounts.finishSignOut" : "settings.main.removeSignInDetailsFrom")
    }

    private func remove() {
        removing = true
        error = nil
        Task {
            do {
                try await model.deleteCredentials(profile)
                dismiss()
            } catch {
                // Signing out did not finish: the account
                // stays saved, and this button with it.
                self.error = AppModel.describe(error)
            }
            removing = false
        }
    }

    /// What Connect did. Only `.connected` saved the entries; after anything
    /// else they stay in the form to be fixed and sent again.
    private func connectOutcome(_ outcome: SchoolConnectOutcome) -> some View {
        Section {
            switch outcome {
            case let .connected(presentation):
                Text(SchoolSessionText.line(presentation)).foregroundStyle(Theme.ok)
            case let .refused(_, _, presentation), let .needsWeb(_, _, presentation):
                Text(SchoolSessionText.reason(presentation) ?? SchoolSessionText.state(presentation))
                    .foregroundStyle(outcomeIsRefusal(outcome) ? Theme.danger : Theme.warn)
                Text(t("schoolSession.connect.notSaved")).font(.footnote).foregroundStyle(Theme.muted)
                recoveryButtons(presentation)
            case let .unreachable(presentation), let .stopped(presentation):
                Text(SchoolSessionText.line(presentation)).foregroundStyle(Theme.warn)
            case let .notSaved(presentation):
                Text(SchoolSessionText.line(presentation)).foregroundStyle(Theme.danger)
            }
        }
    }

    private func outcomeIsRefusal(_ outcome: SchoolConnectOutcome) -> Bool {
        if case .refused = outcome { return true }
        return false
    }

    private func status(_ session: SchoolProfileSession) -> some View {
        Section {
            Text(SchoolSessionText.line(session))
                .foregroundStyle(session.state == .refused ? Theme.danger : Theme.warn)
            recoveryButtons(session.presentation)
        } footer: {
            if session.state == .refused { Text(t("schoolSession.retry.otherDevice")) }
        }
    }

    @ViewBuilder
    private func recoveryButtons(_ presentation: SignInPresentation) -> some View {
        SchoolPageRecovery(presentation: presentation, profile: profile)
        if presentation.recovery.contains(.retry) {
            let wait = SchoolSessionText.retryWait(presentation)
            Button {
                Task { await retry() }
            } label: {
                if retrying { ProgressView() } else { Text(wait ?? t("common.retry")) }
            }
            .disabled(retrying || wait != nil)
        }
    }

    private func retry() async {
        retrying = true
        defer { retrying = false }
        do {
            try await model.retrySchool(profile)
        } catch {
            self.error = AppModel.describe(error)
        }
    }

    /// Signed in, Connect only has something to do once an entry changed.
    private var changed: Bool {
        !password.isEmpty || !otpSecret.isEmpty || !matrix.isEmpty || username != (summary?.username ?? "")
    }

    private func save() async {
        saving = true
        defer { saving = false }
        error = nil
        outcome = nil
        do {
            outcome = try await model.connect(
                profile,
                SchoolCredentials(username: username, password: password, otpSecret: otpSecret, matrix: matrix))
            // The secrets are saved now; the fields go back to "enter only to change".
            if case .connected = outcome {
                password = ""
                otpSecret = ""
                matrix = ""
                // Signed in: back to Settings, where the account shows connected.
                dismiss()
            }
        } catch {
            self.error = AppModel.describe(error)
        }
    }
}

/// The school page Core's recovery names for an account, on the Web tab: the
/// portal's start page as it is, where the person signs in and sets up school
/// OTP by hand; the account's portal; or the LMS. The account page and
/// Today's banner show the same buttons.
struct SchoolPageRecovery: View {
    let presentation: SignInPresentation
    let profile: SchoolAuthProfile
    @Environment(WebRouter.self) private var web
    @Environment(Navigator.self) private var navigator

    var body: some View {
        if presentation.recovery.contains(.setUpOtpOnPortal) {
            Button(t("schoolSession.openPortal")) {
                web.showUnsigned(.sciencePortal)
                navigator.tab = .web
            }
        }
        if presentation.recovery.contains(.openSchoolPage) {
            Button(t("settings.schoolAccounts.showPage")) {
                show(profile == .science ? .sciencePortal : .tokyoPortal)
            }
        }
        if presentation.recovery.contains(.openLms) {
            Button(t("settings.schoolAccounts.showPage")) { show(.scienceLms) }
        }
    }

    private func show(_ site: SchoolSite) {
        web.showTab(site)
        navigator.tab = .web
    }
}
