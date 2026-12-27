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
    /// The form as its author has it. It lives with the page's place on the
    /// stack: on iPad another tab or a turned screen builds the page again.
    let open: OpenReviewForm

    @MainActor
    init(subject: String?, courseId: String? = nil) {
        self.subject = subject
        self.courseId = courseId
        open = OpenReviewForm()
    }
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

    static func group(_ group: String) -> String { t("courseReviews.group.\(group)") }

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

    static func filter(_ tag: BrowseTag) -> String {
        switch tag {
        case .noExam: t("courseReviews.filter.noExam")
        case .noAttendance: t("courseReviews.filter.noAttendance")
        case .lightWork: t("courseReviews.filter.lightWork")
        case .openBook: t("courseReviews.filter.openBook")
        case .likePastPapers: t("courseReviews.filter.likePastPapers")
        }
    }

    /// Where one of the person's own reviews stands.
    static func state(_ state: ReviewState) -> String {
        switch state {
        case .unsent: t("courseReviews.state.unsent")
        case .refused: t("courseReviews.state.refused")
        case .pending: t("courseReviews.state.pending")
        case .waiting: t("courseReviews.state.waiting")
        case .`public`: t("courseReviews.state.public")
        }
    }

    static func teachers(_ names: [String]) -> String { names.joined(separator: "・") }

    /// A block's teachers, or that none was named.
    static func title(_ block: TeacherBlock) -> String {
        block.teachers.isEmpty ? t("courseReviews.noTeacher") : teachers(block.teachers)
    }

    static func band(_ band: String) -> String { t("courseReviews.band.\(band)") }

    /// A year, the later years together, or 2021 and before.
    static func period(_ period: ReviewPeriod) -> String {
        if period.early { return t("courseReviews.early") }
        return period.year.map { String($0) } ?? t("courseReviews.recent")
    }

    /// A report's length, or something allowed in the exam, with its count.
    static func detail(_ detail: TagDetail) -> String {
        switch detail {
        case let .bring(tag, count):
            "\(Self.tag(tag)) \(count)"
        case let .length(report, unit, low, high, count):
            [Self.report(report), length(unit, low, high), String(count)].compactMap { $0 }.joined(separator: " ")
        }
    }

    private static func report(_ kind: ReportKind) -> String {
        switch kind {
        case .final: t("courseReviews.report.final")
        case .midterm: t("courseReviews.report.midterm")
        case .everyClass: t("courseReviews.report.everyClass")
        case .other: t("courseReviews.report.other")
        }
    }

    private static func length(_ unit: LengthUnit, _ low: UInt32?, _ high: UInt32?) -> String? {
        let range: String
        switch (low, high) {
        case let (low?, high?) where low == high: range = String(low)
        case let (low?, high?): range = t("courseReviews.range.between", ["low": Int(low), "high": Int(high)])
        case let (low?, nil): range = t("courseReviews.range.from", ["low": Int(low)])
        case let (nil, high?): range = t("courseReviews.range.to", ["high": Int(high)])
        case (nil, nil): return nil
        }
        return switch unit {
        case .characters: t("courseReviews.unit.characters", ["range": range])
        case .words: t("courseReviews.unit.words", ["range": range])
        case .pages: t("courseReviews.unit.pages", ["range": range])
        }
    }
}

/// The one chip of course reviews: a tag on a list row, or a choice in a filter or the form (`selected`).
struct ReviewChip: View {
    let title: String
    var selected = false
    var systemImage: String?

    var body: some View {
        HStack(spacing: Theme.space2) {
            if let systemImage { Image(systemName: systemImage) }
            Text(title)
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

/// Recommend or not as a thumb, where the words do not fit. Pressable, it is
/// filled once chosen; VoiceOver reads the answer.
struct ReviewThumb: View {
    let tag: String
    var selected = false

    var body: some View {
        Image(systemName: tag == "all.recommend" ? "hand.thumbsup" : "hand.thumbsdown")
            .symbolVariant(selected ? .fill : .none)
            .accessibilityLabel(ReviewLabels.tag(tag))
            .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// Reviews need an identity, set up in Settings.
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
