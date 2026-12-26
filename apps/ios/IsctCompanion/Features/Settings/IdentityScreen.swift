import IsctCore
import SwiftUI
import VisionKit

/// Settings → Anonymous identity: whatever Core says this device's identity
/// is, and the steps it allows from there. Enrol and Replace sign in with
/// the school Google account in a web authentication session.
struct IdentityScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var busy = false
    @State private var problem: String?
    @State private var phrase = ""
    @State private var scanning = false
    @State private var keepReviews = false
    @State private var deletedFrom: String?
    @State private var qr = SavedSecretAccess(.identityQr)
    @State private var words = SavedSecretAccess(.identityPhrase)

    var body: some View {
        List {
            Group {
                // Empty when the account had no row left to delete.
                if let deletedFrom, !deletedFrom.isEmpty {
                    Section { Text(t("identity.deleted", ["from": deletedFrom])) }
                }
                if let status = model.identityStatus { sections(status) }
            }
            .themedRows()
        }
        .themedList()
        .disabled(busy)
        .overlay { if model.identityStatus == nil || busy { ProgressView() } }
        .navigationTitle(t("identity.title"))
        .navigationBarTitleDisplayMode(.inline)
        .task { await run(.status) }
        .hidesSecrets(qr, words)
        .pageProblem(problem) { problem = nil }
    }

    @ViewBuilder
    private func sections(_ status: IdentityStatus) -> some View {
        switch status {
        case .unavailable:
            Section { Text(t("identity.unavailable")).foregroundStyle(Theme.muted) }
        case let .none(synced):
            none(synced: synced)
        case .enrolling:
            Section {
                Text(t("identity.enrolling"))
                enrolButton
            }
        case let .waiting(from):
            Section { Text(t("identity.waiting", ["from": from])) }
        case let .ready(registered):
            ready(registered: registered)
        }
    }

    // MARK: No identity

    @ViewBuilder
    private func none(synced: Bool) -> some View {
        Section {
            Text(t("identity.intro"))
            enrolButton
        } footer: {
            Text(t("identity.enrolNote"))
        }
        if synced {
            Section {
                Button(t("identity.useSynced")) { Task { await run(.useSynced) } }
            } footer: {
                Text(t("identity.syncedNote"))
            }
        }
        Section(t("identity.restore")) {
            TextField(t("identity.restorePlaceholder"), text: $phrase, axis: .vertical)
                .lineLimit(2...4)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .privacySensitive()
            Button(t("common.restore")) { Task { await restore(phrase) } }
                .disabled(phrase.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            if DataScannerViewController.isSupported {
                Button(t("identity.scan"), systemImage: "qrcode.viewfinder") { scanning = true }
                    .appNoticeFlow(scanning)
                    .sheet(isPresented: $scanning) {
                        QRScanner { payload in
                            scanning = false
                            Task { await restore(payload) }
                        }
                        .ignoresSafeArea()
                    }
            }
        }
        Section {
            Button(t("identity.lost"), role: .destructive) {
                model.notices.confirm(title: t("identity.lost"), message: t("identity.lostNote"),
                                      action: t("identity.lost"), destructive: true) {
                    Task { await run(.replace) }
                }
            }
        } footer: {
            Text(t("identity.lostNote"))
        }
    }

    private var enrolButton: some View {
        Button(t("identity.enrol")) { Task { await enrol() } }
            .fontWeight(.semibold)
    }

    // MARK: Ready

    @ViewBuilder
    private func ready(registered: Bool) -> some View {
        Section {
            Label(t("identity.ready"), systemImage: "checkmark.circle.fill")
                .foregroundStyle(Theme.ok, Theme.ink)
            NavigationLink(value: MyReviewsRoute()) { Text(t("courseReviews.mine")) }
        }
        Section {
            if registered {
                Button(t("identity.showQr"), systemImage: "qrcode") { qr.toggle(model) }
                    .disabled(qr.busy)
                if let svg = qr.value, scenePhase == .active {
                    SvgView(svg: svg)
                        .aspectRatio(1, contentMode: .fit)
                        .frame(maxWidth: 260)
                        .frame(maxWidth: .infinity)
                        .privacySensitive()
                }
                HStack(spacing: Theme.space6) {
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(t("identity.showPhrase"))
                        Text(scenePhase == .active ? words.value ?? "••••••••" : "••••••••")
                            .font(.subheadline.monospaced())
                            .foregroundStyle(Theme.muted)
                            .textSelection(.enabled)
                            .privacySensitive()
                    }
                    Spacer(minLength: 0)
                    SavedSecretButtons(saved: words)
                }
            } else {
                Text(t("identity.phraseNotYet")).foregroundStyle(Theme.muted)
            }
        } header: {
            Text(t("identity.transfer"))
        } footer: {
            if registered { Text(t("identity.secretWarning")) }
        }
        Section {
            Toggle(t("identity.deleteKeepReviews"), isOn: $keepReviews)
            Button(t("identity.delete"), role: .destructive) {
                model.notices.confirm(title: t("identity.delete"), message: t("identity.deleteNote"),
                                      action: t("common.delete"), destructive: true) {
                    Task { await run(.delete(keepReviews: keepReviews)) }
                }
            }
        } footer: {
            Text(t("identity.deleteNote"))
        }
    }

    // MARK: Actions

    /// Runs one step; a deletion answers when the account's row goes, then
    /// the status is read again. A closed sign-in is no failure.
    @discardableResult
    private func run(_ action: IdentityAction) async -> Bool {
        busy = true
        problem = nil
        defer { busy = false }
        do {
            if case let .deleted(from) = try await model.identity(action) {
                qr.hide()
                words.hide()
                deletedFrom = from
                _ = try await model.identity(.status)
            }
            return true
        } catch let error as SdkError where error.code == .cancelled {
            return false
        } catch is CancellationError {
            return false
        } catch {
            problem = AppModel.describe(error)
            return false
        }
    }

    private func restore(_ typed: String) async {
        if await run(.restore(phrase: typed)) { phrase = "" }
    }

    /// After a first identity, Past exams is offered once when it is not
    /// connected; yes starts its own sign-in.
    private func enrol() async {
        guard await run(.enrol), case .ready? = model.identityStatus else { return }
        guard case let .account(account)? = try? await model.examShare(.account),
            account.status == .disconnected
        else { return }
        model.notices.confirm(title: t("courseInfo.pastExams"), message: t("identity.pastExamsOffer"),
                              action: t("examShare.connect")) {
            Task {
                do { _ = try await model.examShare(.connect) }
                catch let error as SdkError where error.code == .cancelled {}
                catch { model.notices.show(AppModel.describe(error)) }
            }
        }
    }
}
