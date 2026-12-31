import SwiftUI

/// The person's value beside the published one, and the two ways to settle
/// it, as a section of a form. The form saves the choice, and is disabled as a
/// whole meanwhile.
struct ConflictChoice: View {
    let label: String
    let mine: String
    let published: String
    let onKeep: () -> Void
    let onFollow: () -> Void

    var body: some View {
        Section(label) {
            Text(t("exam.yourEditValue", ["value": mine]))
            Text(t("sessionReview.now", ["value": published]))
            Button(t("exam.usePublished"), action: onFollow)
            Button(t("exam.keepMine"), action: onKeep)
        }
    }
}
