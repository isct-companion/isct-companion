import SwiftUI

/// The person's value beside the published one, and the two ways to settle
/// it, as a section of a form. The caller saves the choice and closes what
/// holds this once it is stored; a choice that fails says why here.
struct ConflictChoice: View {
    let label: String
    let mine: String
    let published: String
    let onKeep: () async throws -> Void
    let onFollow: () async throws -> Void
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        Section(label) {
            Text(t("exam.yourEditValue", ["value": mine]))
            Text(t("sessionReview.now", ["value": published]))
            if let problem { Text(problem).foregroundStyle(Theme.danger) }
            Button(t("exam.usePublished")) { run(onFollow) }.disabled(busy)
            Button(t("exam.keepMine")) { run(onKeep) }.disabled(busy)
        }
    }

    private func run(_ settle: @escaping () async throws -> Void) {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            do { try await settle() } catch { problem = AppModel.describe(error) }
            busy = false
        }
    }
}
