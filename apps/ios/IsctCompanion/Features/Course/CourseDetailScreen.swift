import IsctCore
import SwiftUI
import TipKit

/// The course page as the desktop Lecture Desk lays it out: the course, then
/// its lessons (一般, 1, 2, 演習 1, …) one at a time, each with its own text (授業
/// 計画), its files, the pages, labels and announcements shown in place, and
/// the assignments set in it, which open in place. Content comes from Core's
/// `CourseContent`; links and the files folder from `CourseDetail`. A search
/// lists what Core's `CourseSearch` finds, lesson by lesson.
struct CourseDetailScreen: View {
    let courseId: String
    @Environment(AppModel.self) private var model
    @State private var detail: CourseDetail?
    @State private var content: CourseContent?
    @State private var assignments: [AssignmentDetail] = []
    @State private var lesson: Int?
    /// The way the last page turn went, which sets the pages' transition.
    @State private var step: PageStep = .next
    @State private var opened: Set<String> = []
    /// Bumped when a lesson change is recorded, for its haptic.
    @State private var marks = 0
    @State private var addingDeadline = false
    /// The list of the course's classes and their lessons is open.
    @State private var aligning = false
    /// The lesson whose class date is being chosen.
    @State private var picking: LessonContent?
    /// The title above has scrolled away; the bar shows it then.
    @State private var titleAway = false
    @State private var query = ""
    /// Core's answer for `searched`; nil until it comes.
    @State private var found: CourseSearch?
    @State private var searched = ""

    var body: some View {
        let title = detail?.title ?? ""
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.space7) {
                VStack(alignment: .leading, spacing: Theme.space3) {
                    Text(title)
                        .font(.largeTitle.bold())
                        .foregroundStyle(Theme.ink)
                        .titleScrolledAway($titleAway)
                    Text(subtitle)
                        .font(.subheadline)
                        .foregroundStyle(Theme.muted)
                    ForEach(detail?.roomConflicts ?? [], id: \.self) { ConflictLabel(text: roomChangedText($0)) }
                    examLines
                    links(title: title)
                    roomPlaces
                }
                if !lessons.isEmpty, !searching.isEmpty {
                    results
                } else if !lessons.isEmpty {
                    LessonChips(
                        lessons: lessons,
                        selection: lesson,
                        current: content?.currentSection.map(Int.init),
                        classAt: content?.classAt.flatMap(AppModel.date),
                        select: select,
                        mark: { lesson in
                            if let classAt = content?.classAt { edit { await $0.set(classAt, lesson) } }
                        },
                        choose: { picking = $0 })
                    pages
                } else if detail != nil {
                    ContentUnavailableView(t("course.noMaterialsYet"), systemImage: "doc.text")
                } else {
                    SkeletonRows(rows: 4)
                }
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, Theme.space10)
        }
        .background(Theme.bg)
        .tapDismissesKeyboard()
        .refreshable {
            if let id = lmsCourseId { model.syncHint(.refresh(scope: .course(lmsCourseId: id))) }
        }
        .navigationTitle(titleAway ? title : "")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: t("lms.searchThisCourse"))
        // Asked once typing pauses, and again when the course's content changes.
        .task(id: "\(searching)-\(model.contentRevision)") {
            let asked = searching
            guard !asked.isEmpty else { found = nil; return }
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            let answer = await model.courseSearch(courseId, query: asked)
            guard !Task.isCancelled else { return }
            found = answer
            searched = asked
        }
        .toolbar(.visible, for: .navigationBar)
        .toolbar {
            if content != nil {
                ToolbarItem(placement: .topBarTrailing) {
                    // An icon alone: a calendar on a course reads as its dates.
                    Button(t("lessonDates.title"), systemImage: "calendar") { aligning = true }
                        .labelStyle(.iconOnly)
                }
            }
        }
        .sensoryFeedback(.success, trigger: marks)
        .sheet(isPresented: $aligning) {
            if let content {
                LessonDatesSheet(courseId: content.courseId, edit: edit)
            }
        }
        .sheet(isPresented: Binding(get: { picking != nil }, set: { if !$0 { picking = nil } })) {
            if let picking, let content {
                ClassDatePickerSheet(lesson: picking, classes: content.classes.filter(\.takesPlace)) { item in
                    edit { await $0.set(item.occurrence, picking) }
                }
            }
        }
        .task(id: "\(courseId)-\(model.contentRevision)") {
            guard let loaded = await model.courseDetail(courseId), !Task.isCancelled else { return }
            detail = loaded
            let lessonsRead = await model.courseContent(courseId)
            guard !Task.isCancelled else { return }
            // Core picks where to open: the marked lesson, else the last
            // lesson with material.
            let opening = lesson.flatMap { number in
                lessonsRead?.lessons.contains { Int($0.section) == number } == true ? number : nil
            } ?? lessonsRead?.currentSection.map(Int.init)
            warm(lessonsRead?.lessons ?? [], around: opening)
            content = lessonsRead
            lesson = opening
            var found: [AssignmentDetail] = []
            for id in loaded.assignmentIds {
                if let assignment = await model.assignmentDetail(id) { found.append(assignment) }
            }
            guard !Task.isCancelled else { return }
            assignments = found
        }
        // After a turn, the pages either side of the new one.
        .task(id: lesson) { warm(lessons, around: lesson) }
        // Runs on appear and once the LMS id is known: Core's planner moves
        // this course's reads ahead while it is on screen.
        .task(id: lmsCourseId) {
            if let id = lmsCourseId { model.syncHint(.open(view: .course(lmsCourseId: id))) }
        }
    }

    private var lmsCourseId: UInt64? { detail?.lmsCourseId }

    // MARK: Search

    private var searching: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// The lessons with something found, each with only what was found (all
    /// of it when the lesson's own text matched); assignments outside any
    /// lesson last. Nothing found says so.
    @ViewBuilder
    private var results: some View {
        if let found {
            let items = Set(found.materialIds)
            let work = Set(found.assignmentIds)
            let shown = lessons.filter { found.sections.contains($0.section) }
            let loose = assignments.filter {
                work.contains($0.assignmentId) && content?.otherAssignmentIds.contains($0.assignmentId) == true
            }
            if shown.isEmpty && loose.isEmpty {
                ContentUnavailableView(
                    t("lms.nothingInThisCourseMatches", ["query": searched]), systemImage: "magnifyingglass")
            } else {
                VStack(alignment: .leading, spacing: Theme.space10) {
                    ForEach(shown, id: \.section) { lesson in
                        LessonPage(
                            lesson: lesson,
                            work: assignments.filter {
                                lesson.assignmentIds.contains($0.assignmentId) && work.contains($0.assignmentId)
                            },
                            courseId: courseId,
                            opened: $opened,
                            caption: lesson.name,
                            only: items)
                    }
                    if !loose.isEmpty {
                        LessonPage(lesson: nil, work: loose, courseId: courseId, opened: $opened)
                    }
                }
            }
        } else {
            SkeletonRows(rows: 3)
        }
    }

    // MARK: Lessons

    /// Core's lessons: sections in order, with the rail's labels.
    private var lessons: [LessonContent] { content?.lessons ?? [] }

    private var index: Int? { lessons.firstIndex { Int($0.section) == lesson } }

    /// One lesson at a time; a page moves as one piece, leaving the way the
    /// finger (or the chip row) points.
    private var pages: some View {
        let number = lesson ?? 0
        let shown = lessons.first { Int($0.section) == number }
        let set = workIds(shown)
        let page = LessonPage(
            lesson: shown,
            work: assignments.filter { set.contains($0.assignmentId) },
            courseId: courseId,
            opened: $opened)
        let forward = step == .next
        return ZStack(alignment: .topLeading) {
            page
                .id(number)
                .transition(.asymmetric(
                    insertion: .move(edge: forward ? .trailing : .leading).combined(with: .opacity),
                    removal: .move(edge: forward ? .leading : .trailing).combined(with: .opacity)))
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .contentShape(Rectangle())
        .horizontalPager(canGoPrevious: (index ?? 0) > 0, canGoNext: (index ?? lessons.count) < lessons.count - 1) { turn in
            guard let index else { return }
            let target = lessons[turn == .next ? index + 1 : index - 1]
            select(Int(target.section))
        }
    }

    /// The assignments Core sets in a lesson; those outside any section go
    /// with the first page.
    private func workIds(_ shown: LessonContent?) -> [String] {
        guard let shown else { return [] }
        let others = shown.section == lessons.first?.section ? content?.otherAssignmentIds ?? [] : []
        return shown.assignmentIds + others
    }

    private func select(_ target: Int) {
        guard target != lesson else { return }
        let from = index ?? 0
        let to = lessons.firstIndex { Int($0.section) == target } ?? 0
        let html = Self.html(of: lessons[to])
        step = to < from ? .previous : .next
        // The leaving page takes its removal from `step`: let it render with
        // the new step once before it is removed. The page's text renders
        // there too, not here: a swipe calls this from the pager's gesture
        // update, and WebKit's HTML import spins the run loop (`HTMLText`).
        DispatchQueue.main.async {
            HTMLCache.warm(html)
            withAnimation(PageRelease.turn) { lesson = target }
        }
    }

    /// Sends a lesson change (confirmed with Undo), then re-reads which
    /// lesson each class is and where the course is.
    private func edit(_ change: @escaping (LessonEdits) async -> Bool) {
        guard let content else { return }
        let edits = LessonEdits(model: model, courseId: courseId, content: content)
        Task {
            guard await change(edits) else { return }
            marks += 1
            if let reread = await model.courseContent(courseId) { self.content = reread }
        }
    }

    /// Renders the text of a lesson and its neighbours ahead of display, so a
    /// page has its height before it moves in.
    private func warm(_ lessons: [LessonContent], around number: Int?) {
        guard let center = lessons.firstIndex(where: { Int($0.section) == number }) else { return }
        for index in max(center - 1, 0)...min(center + 1, lessons.count - 1) {
            HTMLCache.warm(Self.html(of: lessons[index]))
        }
    }

    private static func html(of lesson: LessonContent) -> [String] {
        [lesson.summaryHtml] + lesson.items.compactMap(\.bodyHtml) + lesson.items.flatMap { $0.posts.map { $0.body.preferred } }
    }

    /// Items in LMS order: text shown in place stands on its own; runs of
    /// files and links share one card.
    static func groups(_ items: [LessonItem]) -> [[LessonItem]] {
        var groups: [[LessonItem]] = []
        for item in items {
            if item.hasInlineContent || groups.last?.last?.hasInlineContent == true || groups.isEmpty {
                groups.append([item])
            } else {
                groups[groups.count - 1].append(item)
            }
        }
        return groups
    }

    // MARK: Header

    /// Where each room is.
    private var roomPlaces: some View {
        ForEach(detail?.rooms ?? [], id: \.label) { room in
            if let line = room.line {
                Text(line)
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
            }
        }
    }

    /// `CSC.T273 · 月 3–4限 · W5-101`, `CSC.T273 · Mon Periods 3–4 · W5-101`
    private var subtitle: String {
        let days = Format.weekdays
        var parts = [detail?.code].compactMap { $0 }
        if let meeting = detail?.meetings.first {
            let periods = meeting.periods.flatMap { span in
                span.first.flatMap { first in span.last.flatMap { Format.periods([first, $0]) } }
            }
            let day = Int(meeting.days.first ?? 0)
            parts.append([days[min(max(day, 0), 6)], periods ?? "\(meeting.startTime)–\(meeting.endTime)"].joined(separator: " "))
            if !meeting.roomLabel.isEmpty { parts.append(meeting.roomLabel) }
        }
        return parts.joined(separator: " · ")
    }

    /// `試験 · 11/27 5–6限 · W9-202`, one line per exam or quiz of this
    /// course; a cancelled one is struck through, a changed one warned.
    @ViewBuilder
    private var examLines: some View {
        ForEach(detail?.exams ?? [], id: \.id) { exam in
            Text(Self.examLine(exam))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Theme.warn)
                .strikethrough(exam.status == "cancelled")
            if let conflict = exam.conflict {
                ExamConflictLabel(conflict: conflict)
            }
        }
    }

    static func examLine(_ exam: ExamView) -> String {
        var when = Format.shownDate(exam.date)
        if let periods = Format.periods(exam.periods) {
            when += " \(periods)"
        } else if let start = exam.startTime, let end = exam.endTime {
            when += " \(start)–\(end)"
        }
        return ([exam.kind == "quiz" ? t("common.quiz") : t("common.exam"), when] + (exam.roomLabel.isEmpty ? [] : [exam.roomLabel])).joined(separator: " · ")
    }

    /// The course's links as one wrapping flow of chips, never a row to
    /// swipe: シラバス, LMS, each room on the campus map (a chip shows
    /// only once Core can place it), adding a deadline, then the
    /// course's past exams, in Android's order.
    @ViewBuilder
    private func links(title: String) -> some View {
        FlowLayout {
            if let syllabus = detail?.syllabusUrl {
                NavigationLink(value: WebRouter.PushedPage(site: .syllabus, target: syllabus, title: title)) {
                    LinkChip(title: t("common.syllabus"), icon: "doc.text")
                }
            }
            if let lms = detail?.lmsUrl {
                NavigationLink(value: WebRouter.PushedPage(site: .scienceLms, target: lms, title: title)) {
                    LinkChip(title: "LMS", icon: "globe")
                }
            }
            ForEach(detail?.rooms ?? [], id: \.label) { room in
                RoomMapButton(room: room.room) {
                    LinkChip(title: room.label, icon: "map").lineLimit(1)
                }
            }
            Button {
                addingDeadline = true
            } label: {
                LinkChip(title: t("assignments.addAssignment"), icon: "plus")
            }
            NavigationLink(value: PastExamsRoute(courseId: courseId)) {
                LinkChip(title: t("examShare.openCourse"), icon: "doc.on.doc")
            }
        }
        .buttonStyle(PressableStyle())
        .sheet(isPresented: $addingDeadline) {
            CustomDeadlineEditor(
                existing: nil,
                course: DeadlineCourseChoice(courseId: courseId, code: nil, title: title)
            )
        }
    }
}

/// Core's rail labels (一般, 1, 2, 演習 1, …), as on the desktop lesson rail;
/// the chosen one stays in view. A dot marks where the course is (Core's
/// `currentSection`); a long press makes a lesson the one of the coming (or
/// today's) class, or of a class date the person chooses.
private struct LessonChips: View {
    let lessons: [LessonContent]
    let selection: Int?
    let current: Int?
    let classAt: Date?
    let select: (Int) -> Void
    let mark: (LessonContent) -> Void
    let choose: (LessonContent) -> Void

    private var classDay: String? {
        classAt.map { Format.shownDate($0) }
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: Theme.space3) {
                    ForEach(lessons, id: \.section) { lesson in
                        chip(lesson)
                    }
                }
            }
            .onAppear { proxy.scrollTo(selection, anchor: .center) }
            .onChange(of: selection) { withAnimation(.smooth(duration: Theme.motionBase)) { proxy.scrollTo(selection, anchor: .center) } }
        }
        .popoverTip(LessonMarkTip(), arrowEdge: .top)
    }

    private func chip(_ lesson: LessonContent) -> some View {
        let selected = Int(lesson.section) == selection
        return VStack(spacing: Theme.space2) {
            Button {
                select(Int(lesson.section))
            } label: {
                Text(lesson.label)
                    .font(.subheadline.weight(.semibold).monospacedDigit())
                    .lineLimit(1)
                    .frame(minWidth: 34, maxWidth: 160)
                    .padding(.horizontal, Theme.space5)
                    .padding(.vertical, Theme.space4)
                    .foregroundStyle(selected ? Theme.accentInk : Theme.ink)
                    .background(selected ? Theme.accent : Theme.surface, in: Capsule())
                    .contentShape(.contextMenuPreview, Capsule())
            }
            .buttonStyle(PressableStyle())
            .contextMenu {
                if lesson.sectionId != nil {
                    if let classDay {
                        Button(t("course.makeThisTheDayClass", ["day": classDay]), systemImage: "checkmark.circle") { mark(lesson) }
                    }
                    Button(t("lessonDates.chooseClassDate"), systemImage: "calendar") { choose(lesson) }
                }
            }
            Circle()
                .fill(Int(lesson.section) == current ? Theme.accent : .clear)
                .frame(width: 5, height: 5)
                .accessibilityHidden(true)
        }
        .id(Int(lesson.section))
        .accessibilityValue(Int(lesson.section) == current ? Text(t("course.currentLesson")) : Text(""))
    }
}

/// One lesson's whole content, so it moves as one piece: its title, its text
/// (授業計画), its items in LMS order, and the assignments set in it.
private struct LessonPage: View {
    let lesson: LessonContent?
    let work: [AssignmentDetail]
    let courseId: String
    @Binding var opened: Set<String>
    /// Above the heading: which lesson this is, for a search's list.
    var caption: String?
    /// The items to show, by material id; all when nil.
    var only: Set<String>?

    private var items: [LessonItem] {
        (lesson?.items ?? []).filter { only?.contains($0.materialId) ?? true }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space7) {
            if let caption {
                Text(caption)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Theme.muted)
            }
            // Headed by the plan's first line, as a desktop lesson is, else
            // by its title.
            if let heading = lesson.flatMap({ $0.summary.isEmpty ? $0.title : .some($0.summary) }), !heading.isEmpty {
                Text(heading)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(Theme.ink)
            }
            if let summary = lesson?.summaryHtml, !summary.isEmpty {
                HTMLText(html: summary, courseId: courseId, originalHTML: lesson?.originalSummaryHtml)
                    .padding(Theme.space8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
            }
            ForEach(CourseDetailScreen.groups(items), id: \.first?.materialId) { group in
                if let item = group.first, group.count == 1, item.hasInlineContent {
                    InlineItem(item: item, courseId: courseId)
                } else {
                    Card {
                        ForEach(Array(group.enumerated()), id: \.element.materialId) { index, item in
                            if index > 0 { RowDivider() }
                            MaterialButton(title: item.title, kind: item.kind, source: item.source, courseId: courseId)
                        }
                    }
                }
            }
            if !work.isEmpty {
                // The stack's spacing is the only gap above it (SectionLabel
                // would add its own top padding).
                Text(t("common.assignments"))
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Theme.muted)
                    .padding(.horizontal, Theme.space8)
                ForEach(work, id: \.assignmentId) { assignment in
                    AssignmentCard(
                        assignment: assignment,
                        expanded: Binding(
                            get: { opened.contains(assignment.assignmentId) },
                            set: { if $0 { opened.insert(assignment.assignmentId) } else { opened.remove(assignment.assignmentId) } }))
                }
            }
            if items.isEmpty && lesson?.summaryHtml.isEmpty != false && work.isEmpty {
                ContentUnavailableView(t("course.noMaterialsForThisLesson"), systemImage: "doc.text")
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }
}

private struct LinkChip: View {
    let title: String
    let icon: String

    var body: some View {
        Label(title, systemImage: icon)
            .font(.footnote.weight(.semibold))
            .padding(.horizontal, Theme.space5)
            .padding(.vertical, Theme.space3)
            .foregroundStyle(Theme.accent)
            .background(Theme.accentSoft, in: Capsule())
    }
}

private extension LessonItem {
    var hasInlineContent: Bool { bodyHtml != nil || !posts.isEmpty }
}

/// A page, label or announcement shown in place, as on the desktop.
private struct InlineItem: View {
    let item: LessonItem
    let courseId: String

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            switch item.kind {
            case .page:
                Text(item.title).font(.headline).foregroundStyle(Theme.ink)
            case .forum:
                Label(item.title, systemImage: "megaphone").font(.headline).foregroundStyle(Theme.ink)
            default:
                EmptyView()
            }
            if let html = item.bodyHtml { HTMLText(html: html, courseId: courseId, originalHTML: item.originalBodyHtml) }
            ForEach(item.posts, id: \.id) { post in
                Text(post.title.isEmpty ? t("lms.announcement") : post.title).font(.headline)
                if let date = Format.date(post.postedAt) {
                    Text("\(Format.shownDate(date)) \(Format.time(date))")
                        .font(.footnote).foregroundStyle(Theme.muted)
                }
                HTMLText(html: post.body.preferred, courseId: courseId, originalHTML: post.body.original)
            }
        }
        .padding(Theme.space8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
    }
}
