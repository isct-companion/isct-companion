import IsctCore
import SwiftUI

/// The person's own reviews, read after the device's owner check (Core runs
/// it): each one's state, a returned comment's reason, and the tags a model
/// added from the comment, each of which can be taken back.
struct MyReviewsScreen: View {
    @Environment(AppModel.self) private var model
    @State private var page = ReviewPage()
    @State private var mine: MyReviews?
    @State private var asked = false
    /// Counts the times the app was left: an answer from before one shows nothing.
    @State private var hidings = 0
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        List {
            Group {
                if let mine {
                    banners(mine)
                    ForEach(mine.reviews, id: \.draft.subject) { review in
                        MyReviewRow(review: review) { tag in
                            Task { await dropAiTag(review, tag) }
                        } delete: {
                            model.notices.confirm(title: t("courseReviews.deleteConfirm"), action: t("common.delete"),
                                                  destructive: true) {
                                Task { await delete(review) }
                            }
                        }
                    }
                    if mine.needsIdentity {
                        NeedIdentityNotice()
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(Color.clear)
                    } else if mine.reviews.isEmpty {
                        Text(t("courseReviews.none")).foregroundStyle(Theme.muted)
                    }
                } else if asked && !page.busy {
                    // The owner check was closed or the read failed.
                    Text(t("courseReviews.mineLocked")).foregroundStyle(Theme.muted)
                    Button(t("common.retry")) { Task { await load() } }
                }
            }
            .themedRows()
        }
        .themedList()
        .disabled(page.busy && mine != nil)
        .overlay { if mine == nil && page.busy { ProgressView() } }
        .navigationTitle(t("courseReviews.mine"))
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await load() }
        // Back from the form, the list may have changed.
        .onAppear { Task { await load() } }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background {
                hidings += 1
                mine = nil
            } else if phase == .active, mine == nil, !page.busy {
                Task { await load() }
            }
        }
        .reviewPageFeedback(page)
    }

    private func banners(_ mine: MyReviews) -> some View {
        ForEach(Array(Self.notes(mine).enumerated()), id: \.offset) { _, note in
            NoticeBanner(important: note.important) {
                VStack(alignment: .leading, spacing: Theme.space4) {
                    Text(note.text).foregroundStyle(Theme.ink)
                    if let code = note.code {
                        Button(t("courseReviews.copySuspensionCode")) {
                            UIPasteboard.general.string = code
                            model.notices.show(t("settings.credentialImport.copied"))
                        }
                        .fontWeight(.semibold)
                        .buttonStyle(.borderless)
                    }
                }
                .font(.subheadline)
            }
            .listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
        }
    }

    /// Offline, a suspension and a moderator's warning, in that order.
    private static func notes(_ mine: MyReviews) -> [(text: String, important: Bool, code: String?)] {
        var notes: [(text: String, important: Bool, code: String?)] = []
        if mine.offline { notes.append((t("courseReviews.mineOffline"), false, nil)) }
        if let until = mine.suspendedUntil {
            notes.append((t("courseReviews.suspendedUntil", ["until": until]), true, mine.suspensionCode))
        }
        if let warning = mine.warning {
            notes.append((t("courseReviews.warning", ["reason": ReviewLabels.reason(warning)]), true, nil))
        }
        return notes
    }

    private func load() async {
        asked = true
        // Refused by the device check, what it opened before goes too.
        let before = hidings
        let answer = await page.call(model, .mine)
        guard hidings == before else { return }
        if case let .mine(value)? = answer { mine = value } else { mine = nil }
    }

    private func dropAiTag(_ review: MyReview, _ tag: String) async {
        if case .done? = await page.call(model, .dropAiTag(subject: review.draft.subject, tag: tag)) {
            await load()
        }
    }

    private func delete(_ review: MyReview) async {
        if case .done? = await page.call(model, .delete(subject: review.draft.subject)) {
            await load()
        }
    }
}

private struct MyReviewRow: View {
    let review: MyReview
    let dropAiTag: (String) -> Void
    let delete: () -> Void
    @Environment(\.push) private var push

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            Text(review.title).foregroundStyle(Theme.ink)
            if let state = review.state {
                Text(ReviewLabels.state(state)).font(.footnote).foregroundStyle(Theme.muted)
            }
            if let refused = review.refused {
                Text(AppModel.describe(CoreFailure(code: refused, params: [:], detail: "")))
                    .font(.footnote).foregroundStyle(Theme.danger)
            }
            if let reason = review.reason {
                Text(t("courseReviews.textNotPublic", ["reason": ReviewLabels.reason(reason)]))
                    .font(.footnote).foregroundStyle(Theme.muted)
            }
            if !review.draft.tags.isEmpty {
                FlowLayout {
                    ForEach(review.draft.tags, id: \.self) { ReviewChip(title: ReviewLabels.tag($0)) }
                }
            }
            if !review.aiTags.isEmpty {
                Text(t("courseReviews.aiTags")).font(.footnote).foregroundStyle(Theme.muted)
                FlowLayout {
                    ForEach(review.aiTags, id: \.self) { tag in
                        Button { dropAiTag(tag) } label: {
                            ReviewChip(title: ReviewLabels.tag(tag), systemImage: "xmark")
                        }
                        .accessibilityLabel("\(t("courseReviews.removeAiTag")) \(ReviewLabels.tag(tag))")
                    }
                }
            }
            if !review.removedTags.isEmpty {
                Text(t("courseReviews.removedTags")).font(.footnote).foregroundStyle(Theme.muted)
                FlowLayout {
                    ForEach(review.removedTags, id: \.self) { ReviewChip(title: ReviewLabels.tag($0)) }
                }
            }
            HStack(spacing: Theme.space8) {
                Button(t("courseReviews.edit")) { push(ReviewFormRoute(subject: review.draft.subject)) }
                Button(t("courseReviews.delete"), role: .destructive, action: delete)
            }
            .font(.subheadline)
        }
        .buttonStyle(.borderless)
        .padding(.vertical, Theme.space1)
    }
}
