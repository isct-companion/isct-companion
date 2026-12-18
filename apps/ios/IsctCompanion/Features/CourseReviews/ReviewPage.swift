import IsctCore
import SwiftUI

/// One subject's reviews: from a course (`courseId`), whose class Core
/// compares with, or from the list (`subject`).
struct ReviewSubjectRoute: Hashable {
    var subject: String?
    var courseId: String?
    /// Shown in the bar until the page arrives.
    var title: String?
}

/// The review form for one subject, from its page, a course or My reviews.
struct ReviewFormRoute: Hashable {
    var subject: String?
    var courseId: String?
}

/// "Review my courses": every course the person took, by term.
struct ReviewTakenRoute: Hashable {}

/// The person's own reviews, behind the device's owner check.
struct MyReviewsRoute: Hashable {}

/// The one Core call path each review page owns: whether a call is running
/// and its failure.
@MainActor
@Observable
final class ReviewPage {
    private var running = 0
    var problem: String?

    var busy: Bool { running > 0 }

    /// Runs one action; a failure shows its message. A closed owner check
    /// or a left page is no failure.
    func call(_ model: AppModel, _ action: ReviewAction) async -> ReviewAnswer? {
        running += 1
        problem = nil
        defer { running -= 1 }
        do { return try await model.courseReviews(action) }
        catch let error as SdkError where error.code == .cancelled { return nil }
        catch is CancellationError { return nil }
        catch {
            problem = AppModel.describe(error)
            return nil
        }
    }
}

extension View {
    func reviewPageFeedback(_ page: ReviewPage) -> some View {
        pageProblem(page.problem) { page.problem = nil }
    }
}

/// Labels for the values Core answers with, from the shared catalogs.
enum ReviewLabels {
    /// A tag id such as `grade.no-exam`.
    static func tag(_ id: String) -> String {
        t("courseReviews.tag.\(id)")
    }

    static func row(_ row: String) -> String { t("courseReviews.row.\(row)") }

    /// A fixed reason code (a report's, a returned comment's or a warning's).
    static func reason(_ code: String) -> String { t("courseReviews.reason.\(code)") }

    static let reportReasons: [ReportReason] = [
        .attack, .vulgar, .discrimination, .privacy, .offTopic, .examAnswers, .advertising,
    ]

    static func reason(_ reason: ReportReason) -> String {
        switch reason {
        case .attack: Self.reason("attack")
        case .vulgar: Self.reason("vulgar")
        case .discrimination: Self.reason("discrimination")
        case .privacy: Self.reason("privacy")
        case .offTopic: Self.reason("off-topic")
        case .examAnswers: Self.reason("exam-answers")
        case .advertising: Self.reason("advertising")
        }
    }

    static func source(_ source: ReviewSource) -> String {
        switch source {
        case .past: t("courseReviews.source.past")
        case .pastEarly: t("courseReviews.source.pastEarly")
        case .app: t("courseReviews.source.app")
        }
    }

    static func group(_ group: TeacherGroup) -> String {
        switch group {
        case .thisClass: t("courseReviews.group.thisClass")
        case .otherTeachers: t("courseReviews.group.otherTeachers")
        case .all: t("courseReviews.group.all")
        case .noTeacher: t("courseReviews.group.noTeacher")
        }
    }

    static let browseTags: [BrowseTag] = [.noExam, .noAttendance, .lightWork, .openBook, .likePastPapers]

    static func filter(_ tag: BrowseTag) -> String {
        switch tag {
        case .noExam: t("courseReviews.filter.noExam")
        case .noAttendance: t("courseReviews.filter.noAttendance")
        case .lightWork: t("courseReviews.filter.lightWork")
        case .openBook: t("courseReviews.filter.openBook")
        case .likePastPapers: t("courseReviews.filter.likePastPapers")
        }
    }

    /// A comment's state; none without a comment.
    static func textState(_ state: TextState) -> String? {
        switch state {
        case .none: nil
        case .pending: t("courseReviews.state.pending")
        case .waiting: t("courseReviews.state.waiting")
        case .`public`: t("courseReviews.state.public")
        case .returned: t("courseReviews.state.returned")
        }
    }

    /// "2022–2025", one year alone, or nothing.
    static func years(_ first: UInt16?, _ last: UInt16?) -> String? {
        switch (first, last) {
        case let (first?, last?) where first != last:
            t("courseReviews.years", ["first": String(first), "last": String(last)])
        case let (year?, _), let (nil, year?): String(year)
        default: nil
        }
    }

    static func teachers(_ names: [String]) -> String { names.joined(separator: " / ") }
}

/// The one chip of course reviews: a tag on a list row or a subject page
/// (with its count), or a choice in a filter or the form (`selected`).
struct ReviewChip: View {
    let title: String
    var count: UInt32?
    var selected = false
    var systemImage: String?

    var body: some View {
        HStack(spacing: Theme.space2) {
            if let systemImage { Image(systemName: systemImage) }
            Text(title)
            if let count {
                Text(verbatim: String(count))
                    .monospacedDigit()
                    .foregroundStyle(selected ? Theme.accentInk : Theme.muted)
            }
        }
        .font(.subheadline.weight(.medium))
        .lineLimit(1)
        .padding(.horizontal, Theme.space5)
        .padding(.vertical, Theme.space3)
        .foregroundStyle(selected ? Theme.accentInk : Theme.ink)
        .background(selected ? Theme.accent : Theme.surface2, in: Capsule())
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// A tag with its count; a tap shows who said it, by year.
struct TagCountChip: View {
    let tag: TagCount
    @State private var shown = false

    var body: some View {
        Button { shown = true } label: {
            ReviewChip(title: ReviewLabels.tag(tag.tag), count: tag.count)
        }
        .buttonStyle(.borderless)
        .popover(isPresented: $shown) {
            VStack(alignment: .leading, spacing: Theme.space3) {
                Text(t("courseReviews.tagYears")).font(.section).foregroundStyle(Theme.muted)
                ForEach(Array(tag.years.enumerated()), id: \.offset) { _, entry in
                    HStack(spacing: Theme.space6) {
                        Text(entry.year.map { String($0) } ?? t("courseReviews.noYear"))
                        Spacer(minLength: Theme.space6)
                        Text(verbatim: String(entry.count)).monospacedDigit().foregroundStyle(Theme.muted)
                    }
                }
            }
            .padding(Theme.space7)
            .frame(minWidth: 200)
            .presentationCompactAdaptation(.popover)
        }
    }
}

/// Before texts and writing: an identity is needed, set up in Settings.
struct NeedIdentityNotice: View {
    @Environment(\.push) private var push

    var body: some View {
        NoticeBanner(background: Theme.warnSoft) {
            VStack(alignment: .leading, spacing: Theme.space4) {
                Text(t("courseReviews.needIdentity")).foregroundStyle(Theme.ink)
                Button(t("courseReviews.setUpIdentity")) { push(SettingsRoute.identity) }
                    .fontWeight(.semibold)
                    .buttonStyle(.borderless)
            }
            .font(.subheadline)
        }
    }
}

extension IdentityStatus {
    var isReady: Bool {
        if case .ready = self { return true }
        return false
    }
}
