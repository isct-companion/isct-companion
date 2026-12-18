import IsctCore
import SwiftUI

/// 時間割: a dated week of classes and weekly events. Blocks come from Core's
/// `TimetablePage`, whatever quarter the week is in: Monday to Friday, and
/// the weekend when something is on it. The title opens a picker that names
/// each week's quarter (`TimetableYear`). A long press on a class marks one
/// session as an exam, a quiz or 休講 (choosing the checked mark again makes
/// it a plain class) or changes its room; on an empty cell it adds a weekly
/// event there, on an event it opens the event's form. Adding and planning
/// courses stay on desktop.
struct TimetableScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigator.self) private var navigator
    @State private var monday = TimetableScreen.week(of: AppClock.now)
    private var week: TimetablePage? { model.timetableWeeks[monday] }
    @State private var yearSnapshot: (calendar: TimetableYear, revision: Int)?
    @State private var showsPicker = false
    @State private var examDetails: TimetableExamSelection?
    @State private var event: EventRequest?
    @State private var room: CourseRoomRequest?
    @State private var dragOffset: CGFloat = 0
    /// The turn whose strip is still gliding, numbered so that a turn landed
    /// early never lands again when its animation ends.
    @State private var passing: (step: Int, turn: Int)?
    @State private var turns = 0
    @State private var ticks = PageTicks()
    @State private var gridWidth: CGFloat = 390
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Core's equal-row axis for the shown week.
    private var axis: TimetableAxis? { week?.axis ?? model.lastTimetableAxis }
    @State private var gridHeight: CGFloat = 600
    @State private var headerHeight: CGFloat = 0
    @State private var weekdayRowHeight: CGFloat = 0

    /// Period rows share the height the screen leaves, so the week fits
    /// without scrolling (with a floor for very short windows).
    private func rowHeight(_ axis: TimetableAxis?) -> CGFloat {
        max(Self.minimumRow, ((gridHeight - gridHeaderHeight) / CGFloat(axis?.length ?? 12.5)).rounded(.down))
    }

    /// The page at least as tall as the header over a week at the row floor,
    /// so a short window (split view, a large text size) scrolls to the last
    /// period instead of cutting it off. Built from the floor, not the drawn
    /// grid, so the page's height never feeds back into the rows.
    private func pageHeight(_ window: CGFloat) -> CGFloat {
        let floor = gridHeaderHeight + Self.minimumRow * CGFloat(axis?.length ?? 12.5)
        return max(window, headerHeight + Theme.space6 + floor + Theme.space4)
    }

    private static let minimumRow: CGFloat = 30
    /// Budget for the weekday row and its gap, growing with Dynamic Type.
    private var gridHeaderHeight: CGFloat {
        max(54, weekdayRowHeight + Theme.space3)
    }

    var body: some View {
        let weekRevision = model.timetableWeeks.revision
        // One screen tall, so it stays still; only a window too short for the
        // row floor scrolls. No pull to refresh: opening the page renews the
        // grid's data, and a vertical pull would fight the week swipe.
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.space6) {
                let thisWeek = Self.week(of: AppClock.now)
                TimetableHeader(
                    monday: monday,
                    days: WeekGrid.dayCount(week),
                    year: year,
                    exportTerm: shownTerm,
                    atThisWeek: monday == thisWeek,
                    openPicker: { showsPicker = true },
                    toToday: { withAnimation(Motion.base(reduceMotion)) { show(thisWeek) } }
                )
                // Equal by what it shows, so a drag frame does not rebuild it.
                .equatable()
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { headerHeight = $0 }
                pager
                    .frame(maxHeight: .infinity, alignment: .top)
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size in
                        gridHeight = size.height
                        gridWidth = size.width
                    }
                    // The whole frame takes the drag: while a turn glides, the
                    // week under the finger is a neighbour that takes no touches,
                    // and a swipe then must still reach the pan.
                    .contentShape(Rectangle())
                    // The pager offsets each week; the UIKit pan fails a block's
                    // tap once it begins, so a swipe never opens a course.
                    .gesture(PagePan(moved: follow, ended: release))
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, Theme.space4)
            .containerRelativeFrame(.vertical, alignment: .top) { window, _ in pageHeight(window) }
        }
        .scrollBounceBehavior(.basedOnSize, axes: .vertical)
        .background(Theme.bg)
        .sensoryFeedback(.selection, trigger: ticks.count)
        .toolbar(.hidden, for: .navigationBar)
        .onChange(of: navigator.timetableDate, initial: true) { _, date in
            if let date, let day = AppModel.date(date + "T00:00:00+09:00") {
                show(Self.week(of: day))
                navigator.timetableDate = nil
            }
        }
        .onAppear {
            model.syncHint(.open(view: .timetable))
        }
        .task(id: "\(monday.timeIntervalSince1970)-\(weekRevision)") { [monday] in
            guard self.monday == monday, model.timetableWeeks.revision == weekRevision else { return }
            guard let loaded = await model.week(starting: monday), !Task.isCancelled else { return }
            guard self.monday == monday, model.timetableWeeks.revision == weekRevision else { return }
            model.lastTimetableAxis = loaded.axis
            guard let number = await model.academicYear(of: monday),
                year?.year != number || yearSnapshot?.revision != weekRevision || year?.quarters.isEmpty == true
            else { return }
            let calendar = await model.timetableYear(number)
            if !Task.isCancelled, self.monday == monday, model.timetableWeeks.revision == weekRevision, let calendar {
                yearSnapshot = (calendar, weekRevision)
            }
        }
        .sheet(isPresented: $showsPicker) {
            WeekPicker(year: year, monday: monday) { picked in
                withAnimation(Motion.base(reduceMotion)) { show(picked) }
                showsPicker = false
            }
            .presentationDetents([.medium, .large])
        }
        .sheet(item: $event) { request in
            WeeklyEventSheet(request: request)
                .presentationDetents([.large])
        }
        .sheet(item: $room) { request in
            CourseRoomSheet(request: request)
                .presentationDetents([.medium, .large])
        }
        .sheet(item: $examDetails) { selection in
            TimetableExamDetails(selection: selection) { id in
                examDetails = nil
                navigator.push(CourseRoute(id: id, zoom: selection.block.key))
            }
            .presentationDetents([.medium, .large])
        }
    }

    private var year: TimetableYear? { yearSnapshot?.calendar }

    /// The shown week's quarter, once its year reflects the current weeks;
    /// none between quarters.
    private var shownTerm: String? {
        guard yearSnapshot?.revision == model.timetableWeeks.revision else { return nil }
        return year?.weeks.first { $0.monday == AppModel.civil(monday) }?.term
    }

    private func shift(_ weeks: Int) {
        show(Calendar.tokyo.date(byAdding: .day, value: 7 * weeks, to: monday) ?? monday)
    }

    /// The week and its blocks change in the same update. Set apart (the
    /// blocks a frame later, from `onChange`), the grid slid in empty and its
    /// cards popped in where they stand. A jump (今日, the picker, a link)
    /// drops a turn still gliding, so that turn never lands on top of it.
    private func show(_ next: Date) {
        passing = nil
        dragOffset = 0
        monday = next
    }

    /// The weeks lie side by side and follow the finger; a release turns or
    /// settles as `PageRelease` decides (slotledger `approach/motion-course-zoom`).
    /// With Reduce Motion the grid stays put and the week cross-fades.
    private func follow(_ dx: CGFloat) {
        // A drag that starts before a turn rests takes over from the new week.
        if passing != nil { land() }
        ticks.follow(dx, page: gridWidth + Self.weekGap)
        if !reduceMotion { dragOffset = dx }
    }

    private func release(_ dx: CGFloat, velocity: CGFloat) {
        guard let step = PageRelease.step(travel: dx, velocity: velocity, page: gridWidth + Self.weekGap) else {
            ticks.land(nil)
            withAnimation(PageRelease.settle(from: dragOffset, to: 0, velocity: velocity)) { dragOffset = 0 }
            return
        }
        turn(step == .next ? 1 : -1, velocity: velocity)
    }

    private func turn(_ step: Int, velocity: CGFloat = 0) {
        if passing != nil { land() }
        ticks.land(step > 0 ? .next : .previous)
        guard !reduceMotion else {
            withAnimation(Motion.fast(true)) { shift(step) }
            return
        }
        // The strip of weeks carries on to the neighbour; once it rests there,
        // the neighbour becomes the middle week without anything moving.
        let rest = -CGFloat(step) * (gridWidth + Self.weekGap)
        turns += 1
        let number = turns
        passing = (step, number)
        withAnimation(PageRelease.settle(from: dragOffset, to: rest, velocity: velocity), completionCriteria: .removed) {
            dragOffset = rest
        } completion: {
            if passing?.turn == number { land() }
        }
    }

    /// Makes the neighbour the middle week where the strip has carried it.
    private func land() {
        guard let step = passing?.step else { return }
        var settle = Transaction()
        settle.disablesAnimations = true
        withTransaction(settle) { shift(step) }
    }

    // MARK: Grid

    /// Space between two weeks while they pass: past the gutter, so a
    /// neighbour never peeks in at rest.
    private static let weekGap: CGFloat = 2 * Theme.gutter

    /// The previous, shown and next weeks in a row, one page apart. The
    /// neighbours draw from the weeks already read around this one (a
    /// skeleton otherwise), so a swipe shows the next week as it comes in.
    /// Each week keeps its identity by date, so a turn moves the two weeks it
    /// keeps instead of drawing them again; with Reduce Motion the slots keep
    /// it, so a turn cross-fades in place instead of sliding.
    private var pager: some View {
        let page = gridWidth + Self.weekGap
        let today = Calendar.tokyo.startOfDay(for: AppClock.now)
        let current = currentBlock
        let actions = actions
        return ZStack(alignment: .topLeading) {
            ForEach(slots) { place in
                let slot = place.slot, start = place.start
                let week = model.timetableWeeks[start]
                let axis = week?.axis ?? self.axis
                WeekGrid(
                    start: start, week: week, axis: axis, rowHeight: rowHeight(axis),
                    today: today, current: current, actions: actions,
                    addEvent: { day, periods in event = .new(day: day, periods: periods) },
                    turn: { turn($0) },
                    weekdayRow: { if weekdayRowHeight != $0 { weekdayRowHeight = $0 } }
                )
                .equatable()
                .offset(x: CGFloat(slot) * page + dragOffset)
                .allowsHitTesting(slot == 0)
                .accessibilityHidden(slot != 0)
            }
        }
        // Clipped at the screen's edge, not the grid's, so a passing week
        // shows all the way out and never draws over the rail beside the page.
        .padding(.horizontal, Theme.gutter)
        .clipped()
        .padding(.horizontal, -Theme.gutter)
    }

    /// The pager's weeks: each slot with its Monday.
    private var slots: [PagerSlot] {
        [-1, 0, 1].map { slot in
            let start = Calendar.tokyo.date(byAdding: .day, value: 7 * slot, to: monday) ?? monday
            return PagerSlot(slot: slot, start: start, id: reduceMotion ? AnyHashable(slot) : AnyHashable(start))
        }
    }

    /// What a block opens. The screen holds what is open, so a block that
    /// changes under an open form does not close it.
    private var actions: BlockActions {
        BlockActions(
            openExam: { examDetails = TimetableExamSelection(block: $0) },
            editEvent: { event = .edit(id: $0.id) },
            changeRoom: { room = $0 }
        )
    }

    /// The block of the class in progress.
    private var currentBlock: String? {
        guard let today = model.today, today.phase == .inClass else { return nil }
        return today.hero?.occurrence.key
    }

    /// The Monday of the week `date` is in.
    static func week(of date: Date) -> Date {
        let calendar = Calendar.tokyo
        let start = calendar.startOfDay(for: date)
        let sinceMonday = (calendar.component(.weekday, from: start) + 5) % 7
        return calendar.date(byAdding: .day, value: -sinceMonday, to: start) ?? start
    }
}

/// A week's place in the pager, and the identity its grid keeps.
private struct PagerSlot: Identifiable {
    let slot: Int
    let start: Date
    let id: AnyHashable
}
