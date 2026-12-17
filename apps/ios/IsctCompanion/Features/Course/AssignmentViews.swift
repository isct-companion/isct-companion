import IsctCore
import QuickLook
import SwiftUI

/// An assignment pushed from 今日 or 課題: what the course page shows when it
/// opens one in place, as a page of its own.
struct AssignmentRoute: Hashable {
    let id: String
}

struct AssignmentScreen: View {
    let assignmentId: String
    @Environment(AppModel.self) private var model
    @State private var assignment: AssignmentDetail?
    /// Core had no assignment for this id.
    @State private var missing = false
    /// Its title above has scrolled away; the bar shows it then.
    @State private var titleAway = false
    /// Bumped by every pin or hide from the menu, for its tap.
    @State private var acted = 0

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.space7) {
                if let assignment {
                    // The person's own work names its course in its card.
                    if !assignment.custom {
                        NavigationLink(value: CourseRoute(id: assignment.courseId)) {
                            Text(assignment.courseTitle)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(Theme.accent)
                        }
                        .buttonStyle(PressableStyle())
                    }
                    Text(assignment.title)
                        .font(.title.bold())
                        .foregroundStyle(Theme.ink)
                        .titleScrolledAway($titleAway)
                    AssignmentBody(assignment: assignment, onPage: true)
                    if assignment.handInAvailability == .prepareDraft { HandInCard(assignment: assignment) }
                } else if missing {
                    ContentUnavailableView(t("courses.notFound"), systemImage: "doc.questionmark")
                } else {
                    // Shaped like what is coming, while Core reads it.
                    SkeletonRows(rows: 3)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, Theme.space10)
        }
        .background(Theme.bg)
        .navigationTitle(titleAway ? assignment?.title ?? "" : "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbar {
            if let item = model.board?.record.item(assignmentId) {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        AssignmentMarkButtons(item: item, hidden: item.hidden) { acted += 1 }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel(t("forms.moreOptions"))
                }
            }
        }
        // The same tap a list row's pin and hide answer with.
        .sensoryFeedback(.impact(weight: .light), trigger: acted)
        .task(id: "\(assignmentId)-\(model.contentRevision)") {
            let loaded = await model.assignmentDetail(assignmentId)
            guard !Task.isCancelled else { return }
            // A later read that fails keeps what is shown.
            missing = loaded == nil && assignment == nil
            guard let loaded else { return }
            // The text is ready before the page shows it, outside any view update.
            HTMLCache.warm([loaded.bodyHtml])
            assignment = loaded
        }
        .onDeadline(assignment?.deadline.flatMap { $0.state == .remaining ? $0.at : nil }) {
            guard let loaded = await model.assignmentDetail(assignmentId), !Task.isCancelled else { return }
            assignment = loaded
        }
    }
}

/// Work the person added to a course: what it is in one card, then done (or
/// not done again), edit and delete in one line. `onPage` is its own page,
/// which names the course and closes once it is deleted; in a lesson the card
/// around it shows the course's name and the state already.
private struct CustomWorkBody: View {
    let assignment: AssignmentDetail
    let onPage: Bool
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var editing = false
    @State private var deleting = false

    var body: some View {
        let done = assignment.state == .submitted
        VStack(spacing: Theme.space7) {
            Card {
                if onPage, !assignment.courseTitle.isEmpty {
                    // A catalog course the person does not have opens no page.
                    CardLink(route: assignment.courseId.isEmpty ? nil : CourseRoute(id: assignment.courseId)) {
                        fact(t("assignments.course"), assignment.courseTitle)
                    }
                    RowDivider(inset: Theme.rowX)
                }
                HStack(spacing: Theme.space4) {
                    fact(t("assignments.dueDate"), Format.due(assignment.dueAt))
                    if onPage { AssignmentState(assignment: assignment) }
                }
                .padding(.horizontal, Theme.rowX)
                .padding(.vertical, Theme.rowY)
                if let url = assignment.sourceUrl {
                    RowDivider(inset: Theme.rowX)
                    CardLink(route: WebRouter.PushedPage(site: .scienceLms, target: url, title: assignment.title)) {
                        fact(t("assignments.openLink"), URL(string: url)?.host() ?? url)
                    }
                }
            }
            HStack(spacing: Theme.space4) {
                Button {
                    Task { await model.setCustomDeadlineDone(assignment.assignmentId, !done) }
                } label: {
                    Label(t(done ? "assignments.reopen" : "common.done"), systemImage: "checkmark.circle")
                        .font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(CapsuleButtonStyle(level: done ? .secondary : .primary))
                round(t("common.edit"), "pencil", Theme.accent, Theme.accentSoft) { editing = true }
                round(t("common.delete"), "trash", Theme.danger, Theme.dangerSoft) { deleting = true }
            }
        }
        .sheet(isPresented: $editing) { CustomDeadlineEditor(existing: assignment.customValue) }
        .modifier(CustomDeadlineDeletion(isPresented: $deleting, title: assignment.title, assignmentId: assignment.assignmentId) {
            if onPage { dismiss() }
        })
    }

    private func fact(_ name: String, _ value: String) -> some View {
        HStack(spacing: Theme.space4) {
            Text(name).font(.subheadline).foregroundStyle(Theme.muted)
            Spacer(minLength: 0)
            Text(value).foregroundStyle(Theme.ink).lineLimit(2).multilineTextAlignment(.trailing)
        }
    }

    private func round(_ title: String, _ icon: String, _ ink: Color, _ fill: Color, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Image(systemName: icon)
                .foregroundStyle(ink)
                .frame(width: 44, height: 44)
                .background(fill, in: Circle())
        }
        .buttonStyle(PressableStyle())
        .accessibilityLabel(title)
    }
}

/// One assignment inside a lesson: state first, the teacher's text on tap.
struct AssignmentCard: View {
    let assignment: AssignmentDetail
    @Binding var expanded: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space6) {
            Button {
                withAnimation(.smooth(duration: Theme.motionBase)) { expanded.toggle() }
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: Theme.space5) {
                    Text(assignment.title)
                        .font(.body.weight(.semibold))
                        .foregroundStyle(Theme.ink)
                        .multilineTextAlignment(.leading)
                    Spacer(minLength: Theme.space4)
                    AssignmentState(assignment: assignment)
                    Image(systemName: "chevron.down")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Theme.muted)
                        .rotationEffect(.degrees(expanded ? 180 : 0))
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if expanded {
                AssignmentBody(assignment: assignment)
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }
        }
        .padding(Theme.space8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
    }
}

/// Deadline, the LMS text, its files and the way to the submission page, or
/// `CustomWorkBody`. `onPage` is the assignment's own page; a lesson's card
/// shows the state in its heading.
struct AssignmentBody: View {
    let assignment: AssignmentDetail
    var onPage = false
    @Environment(\.push) private var push

    private var linkLabel: String {
        assignment.handInAvailability == .openLms ? "common.openInLMS" : "common.submitInLMS"
    }

    var body: some View {
        if assignment.custom {
            CustomWorkBody(assignment: assignment, onPage: onPage)
        } else {
            school
        }
    }

    private var school: some View {
        VStack(alignment: .leading, spacing: Theme.space7) {
            if onPage {
                HStack(spacing: Theme.space4) {
                    AssignmentState(assignment: assignment)
                    if let due = assignment.dueAt {
                        Text(t("course.dueDate", ["date": Format.due(due)])).font(.subheadline).foregroundStyle(Theme.muted)
                    }
                }
            } else if let due = assignment.dueAt {
                Text(t("course.dueDate", ["date": Format.due(due)])).font(.subheadline).foregroundStyle(Theme.muted)
            }
            if !assignment.bodyHtml.isEmpty {
                HTMLText(html: assignment.bodyHtml, courseId: assignment.courseId, originalHTML: assignment.originalBodyHtml)
            } else if !assignment.details.isEmpty {
                Text(assignment.details).font(.body).foregroundStyle(Theme.ink)
            }
            if !assignment.attachments.isEmpty {
                Card {
                    ForEach(Array(assignment.attachments.enumerated()), id: \.element.url) { index, file in
                        if index > 0 { RowDivider() }
                        MaterialButton(title: file.name, kind: .file, source: file.url, courseId: assignment.courseId)
                    }
                }
            }
            if assignment.handInAvailability != .unavailable, let url = assignment.sourceUrl {
                Button {
                    push(WebRouter.PushedPage(site: .scienceLms, target: url, title: assignment.title))
                } label: {
                    Label(t(linkLabel), systemImage: "arrow.up.forward.square")
                        .font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(CapsuleButtonStyle())
            }
        }
    }
}

/// 提出済 / the grade, or the countdown, in the deadline chip's colours.
private struct AssignmentState: View {
    let assignment: AssignmentDetail

    var body: some View {
        AssignmentDeadlineTag(
            deadline: assignment.deadline,
            submitted: assignment.state == .submitted || assignment.state == .graded,
            // A deadline the person added is done, not handed in.
            grade: assignment.grade ?? (assignment.custom ? t("common.done") : nil)
        )
    }
}

/// A course file or page row with its icon.
struct MaterialButton: View {
    let title: String
    let kind: LessonItemKind
    let source: String?
    let courseId: String

    var body: some View {
        MaterialOpener(title: title, source: source, courseId: courseId) { opening in
            HStack(spacing: Theme.rowGap) {
                Image(systemName: Self.icon(kind)).foregroundStyle(Theme.muted).frame(width: 18)
                Text(title).foregroundStyle(Theme.ink).lineLimit(2).multilineTextAlignment(.leading)
                Spacer(minLength: Theme.space4)
                if opening { ProgressView().controlSize(.small) }
            }
            .padding(.horizontal, Theme.rowX)
            .padding(.vertical, Theme.rowY)
        }
    }

    static func icon(_ kind: LessonItemKind) -> String {
        switch kind {
        case .file: "doc"
        case .folder: "folder"
        case .link, .other: "link"
        case .forum: "bubble.left.and.bubble.right"
        case .page, .label: "doc.text"
        }
    }
}

/// A course item or link opened wherever it is listed or linked.
struct MaterialOpener<Label: View>: View {
    let title: String
    let source: String?
    let courseId: String
    @ViewBuilder var label: (_ opening: Bool) -> Label
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @Environment(\.openURL) private var openURL
    @State private var opening = MaterialOpening()

    var body: some View {
        Button {
            guard let source else { return }
            Task { await opening.open(courseId, source, title: title, at: MaterialPlace(model: model, push: push, openURL: openURL)) }
        } label: {
            label(opening.busy).contentShape(Rectangle())
        }
        .buttonStyle(PressableStyle())
        .disabled(opening.busy)
        .materialOpening(opening)
    }
}

/// What opening needs from the screen it happens on.
struct MaterialPlace {
    let model: AppModel
    let push: PushAction
    let openURL: OpenURLAction

    func show(_ page: SchoolWebTarget, title: String) {
        push(WebRouter.PushedPage(site: page.site, target: page.url, title: title))
    }
}

/// Opens an item or link as Core decides (`open_material`): a file Core
/// fetches with the signed-in LMS session (or from the course folder) shows
/// as its viewer says, a ZIP as a folder, a school page opens in its in-app view, any other page in
/// the system browser. When the file is not shown, the alert offers the LMS
/// page Core names for it. A download that only failed this time asks
/// instead of showing the LMS page: silently doing so made Share hand out a
/// link where it had handed out the file.
@MainActor @Observable
final class MaterialOpening {
    var busy = false
    var preview: URL?
    var notice: String?
    var retrying = false
    /// The LMS page Core named for the item last opened.
    var fallback: SchoolWebTarget?
    var title = ""
    private var last: (course: String, source: String)?

    func open(_ course: String, _ source: String, title: String, at place: MaterialPlace) async {
        last = (course, source)
        self.title = title
        fallback = nil
        busy = true
        defer { busy = false }
        notice = nil
        retrying = false
        switch await place.model.openMaterial(courseId: course, source: source) {
        // How a file shows is Core's (`file_preview`): Markdown on a page of
        // its own, everything else in Quick Look, which previews what iOS can
        // and offers another app for the rest.
        case let .ready(file, _)? where file.viewer == .markdown:
            place.push(CourseMarkdownRoute(path: file.path, title: title))
        case let .ready(file, _)?:
            preview = URL(fileURLWithPath: file.path)
        // A ZIP Core lists opens as a folder of its files.
        case .archive?:
            place.push(CourseArchiveRoute(courseId: course, source: source, title: title))
        case let .page(site, url)?:
            place.push(WebRouter.PushedPage(site: site, target: url, title: title))
        case let .external(url)?:
            if let url = URL(string: url) { place.openURL(url) }
        case let .tooLarge(bytes, page)?:
            fallback = page
            notice = t("lmsFile.thisFileIsTooLarge", ["size": ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)])
        case let .failed(.login, page)?:
            fallback = page
            notice = t("lmsFile.signInToTheLMS")
        case .failed(.network, let page)?, .failed(.timeout, let page)?, .failed(.cancelled, let page)?:
            fallback = page
            retrying = true
        case let .folder(_, page)?, let .missing(page)?:
            // A folder's files are listed on its LMS page.
            place.show(page, title: title)
        case let .failed(_, page)?:
            // What Core could not read (it logged why) still opens on its LMS page.
            if let page { place.show(page, title: title) } else { notice = t("lmsFile.thisCantBeShownHere") }
        case nil:
            notice = t("lmsFile.thisCantBeShownHere")
        }
    }

    func retry(at place: MaterialPlace) async {
        guard let last else { return }
        await open(last.course, last.source, title: title, at: place)
    }
}

extension View {
    /// Shows what `opening` brings up: Quick Look and its alerts.
    func materialOpening(_ opening: MaterialOpening) -> some View {
        modifier(MaterialOpeningPresentation(opening: opening))
    }
}

private struct MaterialOpeningPresentation: ViewModifier {
    @Bindable var opening: MaterialOpening
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @Environment(\.openURL) private var openURL

    func body(content: Content) -> some View {
        let place = MaterialPlace(model: model, push: push, openURL: openURL)
        content
            .quickLookPreview($opening.preview)
            .appNoticeFlow(opening.preview != nil)
            .safeAreaInset(edge: .top, spacing: 0) {
                if let text = opening.notice ?? (opening.retrying ? t("lmsFile.theFileCouldNotBe") : nil) {
                    NoticeBanner(important: true) {
                        VStack(alignment: .leading, spacing: Theme.space4) {
                            Text(text).font(.subheadline).foregroundStyle(Theme.ink)
                            HStack {
                                if opening.retrying {
                                    Button(t("common.tryAgain")) {
                                        opening.retrying = false
                                        Task { await opening.retry(at: place) }
                                    }
                                }
                                if let page = opening.fallback {
                                    Button(t("common.openInLMS")) {
                                        opening.notice = nil
                                        opening.retrying = false
                                        place.show(page, title: opening.title)
                                    }
                                }
                                Spacer()
                                Button {
                                    opening.notice = nil
                                    opening.retrying = false
                                } label: {
                                    Image(systemName: "xmark").accessibilityLabel(t("common.close"))
                                }
                            }
                            .font(.subheadline)
                        }
                    }
                    .padding(.horizontal, Theme.gutter)
                }
            }
    }
}
