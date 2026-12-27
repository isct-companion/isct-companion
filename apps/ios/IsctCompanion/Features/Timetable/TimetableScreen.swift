import IsctCore
import SwiftUI

/// 時間割: a dated week. Blocks come from Core's `TimetablePage` for
/// Monday–Friday and the weekend days Core adds, whatever quarter the week is
/// in; a phone shows five days at a time and the rest scroll into view
/// within the week (slotledger e6w43h). The title opens a picker that names
/// each week's quarter (`TimetableYear`). A long press marks one session as
/// an exam, a quiz or 休講 (choosing the checked mark again makes it a plain
/// class). A weekly event is added from a long press on an empty cell (that
/// day and periods), and a long press on one opens it to edit or delete;
/// adding and planning courses stay on desktop.
struct TimetableScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigator.self) private var navigator
    @State private var monday = TimetableScreen.monday(of: AppClock.now)
    private var week: TimetablePage? { model.timetableWeeks[monday] }
    @State private var yearSnapshot: (calendar: TimetableYear, revision: Int)?
    @State private var showsPicker = false
    @State private var examDetails: TimetableExamSelection?
    @State private var eventForm: EventRequest?
    @State private var dragOffset: CGFloat = 0
    /// How far the shown week's days have scrolled past Monday; a neighbour
    /// always rests at Monday.
    @State private var dayShift: CGFloat = 0
    /// The day shift a drag started from.
    @State private var dragStart: CGFloat?
    /// A day to bring into view once its week is read: today, or a date a
    /// link opened.
    @State private var focusDay: Date?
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
                TimetableHeader(
                    monday: monday,
                    days: WeekGrid.length(week),
                    year: year,
                    exportTerm: shownTerm,
                    atThisWeek: monday == model.timetableMonday,
                    openPicker: { showsPicker = true },
                    toToday: { withAnimation(Motion.base(reduceMotion)) { show(model.timetableMonday, focus: AppClock.now) } }
                )
                // Equal by what it shows, so a drag frame does not rebuild it.
                .equatable()
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { headerHeight = $0 }
                pager
                    // The space the page gives, never the weeks' own size: they
                    // are laid out from it, and measured by themselves would
                    // hold whatever width they had when the window changes.
                    .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity, alignment: .topLeading)
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { fit($0) }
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
        // The page opens on Core's week for today, and follows it when that
        // changes (midnight, a weekend day the week now shows) unless the
        // person moved to another week.
        .onChange(of: model.timetableMonday, initial: true) { old, new in
            if monday == old || monday == Self.monday(of: AppClock.now) && old == new {
                show(new, focus: AppClock.now)
            }
        }
        .onChange(of: navigator.timetableDate, initial: true) { _, date in
            if let date, let day = AppModel.date(date + "T00:00:00+09:00") {
                show(Self.monday(of: day), focus: day)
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
            bringFocusIntoView()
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
        .sheet(item: $eventForm) { request in
            EventSheet(request: request)
                .presentationDetents([.large])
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
    /// drops a turn still gliding, so that turn never lands on top of it. A
    /// week opens at Monday, or where `focus` shows.
    private func show(_ next: Date, focus: Date? = nil) {
        passing = nil
        dragOffset = 0
        dragStart = nil
        dayShift = 0
        monday = next
        focusDay = focus
        bringFocusIntoView()
    }

    /// Scrolls the shown week to `focusDay` once the week is read, as the
    /// last of the columns one screen shows.
    private func bringFocusIntoView() {
        guard let focus = focusDay, let week else { return }
        focusDay = nil
        guard let index = week.agendas.firstIndex(where: { $0.date == AppModel.civil(focus) }) else { return }
        let shown = shownColumns(week.agendas.count)
        dayShift = CGFloat(max(0, index - shown + 1)) * columnStride(shown)
    }

    /// The weeks lie side by side and follow the finger; a release turns or
    /// settles as `PageRelease` decides (slotledger `approach/motion-course-zoom`).
    /// With Reduce Motion the grid stays put and the week cross-fades. A week
    /// with more days than one screen shows scrolls through them first; only
    /// a drag that starts at its first or last day moves the weeks, so one
    /// that scrolls to that day stops there, giving a little.
    private func follow(_ dx: CGFloat) {
        // A drag that starts before a turn rests takes over from the new week.
        if passing != nil { land() }
        let start = dragStart ?? dayShift
        dragStart = start
        let past = overflow(start - dx)
        dayShift = start - dx + past
        let pulls = pullsWeeks(past, from: start)
        ticks.follow(pulls ? past : 0, page: gridWidth + Self.weekGap)
        if !reduceMotion { dragOffset = pulls ? past : past * Self.edgeGive }
    }

    private func release(_ dx: CGFloat, velocity: CGFloat) {
        let start = dragStart ?? dayShift
        let past = overflow(start - dx)
        dragStart = nil
        if pullsWeeks(past, from: start),
            let step = PageRelease.step(travel: past, velocity: velocity, page: gridWidth + Self.weekGap)
        {
            turn(step == .next ? 1 : -1, velocity: velocity)
            return
        }
        ticks.land(nil)
        withAnimation(PageRelease.settle(from: dragOffset, to: 0, velocity: velocity)) { dragOffset = 0 }
        // Within the week the days come to rest on a whole column, carried
        // on a little the way they were thrown.
        let shown = shownColumns(WeekGrid.length(week))
        let stride = columnStride(shown)
        guard stride > 0 else { return }
        let projected = dayShift - velocity * Self.dayThrow
        let rest = min(max((projected / stride).rounded() * stride, 0), maxShift(week))
        withAnimation(PageRelease.settle(from: dayShift, to: rest, velocity: -velocity)) { dayShift = rest }
    }

    /// How far `shift` lies past the shown week's first or last day, toward
    /// the previous week (positive) or the next (negative).
    private func overflow(_ shift: CGFloat) -> CGFloat {
        min(max(shift, 0), maxShift(week)) - shift
    }

    /// Whether a pull `past` the first or last day reaches the weeks: only
    /// from a drag that started at that day.
    private func pullsWeeks(_ past: CGFloat, from start: CGFloat) -> Bool {
        if past > 0 { return start <= 0.5 }
        if past < 0 { return start >= maxShift(week) - 0.5 }
        return false
    }

    /// Seconds of a throw's speed the days carry on for when they settle.
    private static let dayThrow: CGFloat = 0.15
    /// How far the days follow a pull past the day a drag scrolled to.
    private static let edgeGive: CGFloat = 0.2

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

    /// Space the day columns share beside the period column.
    private var dayArea: CGFloat { gridWidth - WeekGrid.periodWidth - WeekGrid.columnSpacing }

    /// The columns one screen shows: five on a phone, more where they fit
    /// at `minimumColumn`, never more than the week has.
    private func shownColumns(_ length: Int) -> Int {
        let fit = Int((dayArea + WeekGrid.columnSpacing) / (Self.minimumColumn + WeekGrid.columnSpacing))
        return min(length, max(5, fit))
    }

    private func columnWidth(_ shown: Int) -> CGFloat {
        max(0, (dayArea - CGFloat(shown - 1) * WeekGrid.columnSpacing) / CGFloat(shown))
    }

    /// Lays the weeks out in `size`, with the same day still first in view.
    private func fit(_ size: CGSize) {
        gridHeight = size.height
        guard size.width != gridWidth else { return }
        let length = WeekGrid.length(week)
        let stride = columnStride(shownColumns(length))
        let first = stride > 0 ? (dayShift / stride).rounded() : 0
        gridWidth = size.width
        dayShift = min(first * columnStride(shownColumns(length)), maxShift(week))
    }

    private func columnStride(_ shown: Int) -> CGFloat { columnWidth(shown) + WeekGrid.columnSpacing }

    /// How far a week's days scroll: the columns past one screen's worth.
    private func maxShift(_ week: TimetablePage?) -> CGFloat {
        let count = WeekGrid.length(week)
        let shown = shownColumns(count)
        return CGFloat(count - shown) * columnStride(shown)
    }

    /// The narrowest day column a wide screen fits more days at.
    private static let minimumColumn: CGFloat = 60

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
        return ZStack(alignment: .topLeading) {
            ForEach(slots) { place in
                let slot = place.slot, start = place.start
                let week = model.timetableWeeks[start]
                let axis = week?.axis ?? self.axis
                WeekGrid(
                    start: start, week: week, axis: axis, rowHeight: rowHeight(axis),
                    columnWidth: columnWidth(shownColumns(WeekGrid.length(week))), dayArea: dayArea,
                    maxShift: maxShift(week), today: today, current: current,
                    openExam: { examDetails = TimetableExamSelection(block: $0) },
                    openEvent: { eventForm = .stored($0.id) },
                    addEvent: { day, periods in eventForm = .new(day: day, periods: periods) },
                    turn: { turn($0) },
                    weekdayRow: { if weekdayRowHeight != $0 { weekdayRowHeight = $0 } }
                )
                .equatable()
                .environment(\.timetableDayShift, slot == 0 ? dayShift : 0)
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

    /// The block of the class in progress.
    private var currentBlock: String? {
        guard let today = model.today, today.phase == .inClass else { return nil }
        return today.hero?.occurrence.key
    }

    /// The Monday of `date`'s week. Which week the page opens on for today
    /// is Core's (`AppModel.timetableMonday`).
    static func monday(of date: Date) -> Date {
        let calendar = Calendar.tokyo
        let start = calendar.startOfDay(for: date)
        let weekday = calendar.component(.weekday, from: start)
        let offset = weekday == 1 ? -6 : 2 - weekday
        return calendar.date(byAdding: .day, value: offset, to: start) ?? start
    }
}

/// A week's place in the pager, and the identity its grid keeps.
private struct PagerSlot: Identifiable {
    let slot: Int
    let start: Date
    let id: AnyHashable
}
