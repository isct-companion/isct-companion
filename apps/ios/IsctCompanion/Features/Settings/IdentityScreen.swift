import IsctCore
import SwiftUI

/// Settings → Anonymous identity: whatever Core says this device's identity
/// is, and the steps it allows from there. Enrol and Replace sign in with
/// the school Google account in a web authentication session.
struct IdentityScreen: View {
    @Environment(AppModel.self) private var model
    @State private var busy = false
    @State private var problem: String?
    @State private var keepReviews = false
    @State private var deletedFrom: String?
    @State private var copyLeft = false

    var body: some View {
        List {
            Group {
                if let deletedFrom {
                    // Empty when the account had no row left to delete.
                    Section {
                        Text(deletedFrom.isEmpty
                            ? t("identity.deletedAll") : t("identity.deleted", ["from": deletedFrom]))
                    }
                }
                if copyLeft { Section { Text(t("identity.copyLeft")) } }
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
        .pageProblem(problem) { problem = nil }
    }

    @ViewBuilder
    private func sections(_ status: IdentityStatus) -> some View {
        switch status {
        case .unavailable:
            Section { Text(t("identity.unavailable")).foregroundStyle(Theme.muted) }
        case .none:
            none
        case .enrolling:
            Section {
                Text(t("identity.enrolling"))
                enrolButton
            }
            Section { deleteButton } footer: { Text(t("identity.deleteNote")) }
        case .ready:
            ready
        }
    }

    // MARK: No identity

    @ViewBuilder
    private var none: some View {
        Section {
            Text(t("identity.intro"))
            enrolButton
        } footer: {
            Text(t("identity.enrolNote"))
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
    private var ready: some View {
        Section {
            Label(t("identity.ready"), systemImage: "checkmark.circle.fill")
                .foregroundStyle(Theme.ok, Theme.ink)
            NavigationLink(value: MyReviewsRoute()) { Text(t("courseReviews.mine")) }
        } footer: {
            Text(t("identity.readyNote"))
        }
        Section {
            Toggle(t("identity.deleteKeepReviews"), isOn: $keepReviews)
            deleteButton
        } footer: {
            Text(t("identity.deleteNote"))
        }
    }

    private var deleteButton: some View {
        Button(t("identity.delete"), role: .destructive) {
            model.notices.confirm(title: t("identity.delete"), message: t("identity.deleteNote"),
                                  action: t("common.delete"), destructive: true) {
                Task { await run(.delete(keepReviews: keepReviews)) }
            }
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
            if case let .deleted(from, left) = try await model.identity(action) {
                deletedFrom = from
                copyLeft = left
                _ = try await model.identity(.status)
            }
            return true
        } catch is CancellationError {
            return false
        } catch {
            if (error as? SdkError)?.code != .cancelled { problem = AppModel.describe(error) }
            // A refused or closed sign-in may have changed what this device has.
            if case .status = action {} else { _ = try? await model.identity(.status) }
            return false
        }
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
