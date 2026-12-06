import IsctCore
import SwiftUI

/// 時間割: a dated week. Blocks come from Core's `TimetablePage` for
/// Monday–Friday, whatever quarter the week is in; the title opens a picker
/// that names each week's quarter (`TimetableYear`). A long press marks one
/// session as an exam, a quiz or 休講 (choosing the checked mark again makes
/// it a plain class); long-pressing an empty slot or tapping `+` adds a
/// personal event (weekly or one-time) or manual course.
struct TimetableScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigator.self) private var navigator
    @State private var monday = TimetableScreen.monday(of: AppClock.now)
    private var week: TimetablePage? { model.timetableWeeks[monday] }
    @State private var yearSnapshot: (calendar: TimetableYear, revision: Int)?
    @State private var showsPicker = false
    @State private var examDetails: TimetableExamSelection?
    @State private var eventSheet: TimetableEventDraft?
    @State private var longPressTick = 0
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
                let thisWeek = Self.monday(of: AppClock.now)
                TimetableHeader(
                    monday: monday,
                    year: year,
                    exportTerm: shownTerm,
                    atThisWeek: monday == thisWeek,
                    openPicker: { showsPicker = true },
                    toToday: { withAnimation(Motion.base(reduceMotion)) { show(thisWeek) } },
                    addEvent: { openNewEvent(date: AppModel.civil(monday), day: 1, start: "13:30", end: "15:10") }
                )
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
        .sensoryFeedback(.impact(weight: .medium), trigger: longPressTick)
        .toolbar(.hidden, for: .navigationBar)
        .onChange(of: navigator.timetableDate, initial: true) { _, date in
            if let date, let day = AppModel.date(date + "T00:00:00+09:00") {
                show(Self.monday(of: day))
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
        .sheet(item: $examDetails) { selection in
            TimetableExamDetails(selection: selection) { id in
                examDetails = nil
                navigator.push(CourseRoute(id: id, zoom: selection.block.key))
            }
            .presentationDetents([.medium, .large])
        }
        .sheet(item: $eventSheet) { draft in
            TimetableEventSheet(initial: draft, periodPresets: periodPresets) {
                eventSheet = nil
            }
            .presentationDetents([.large])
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
    /// settles as `PageRelease` decides (slotledger `approach/motion-week-swipe`).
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

    private func days(from start: Date) -> [Date] {
        (0..<5).compactMap { Calendar.tokyo.date(byAdding: .day, value: $0, to: start) }
    }

    /// Space between two weeks while they pass: past the gutter, so a
    /// neighbour never peeks in at rest.
    private static let weekGap: CGFloat = 2 * Theme.gutter

    /// The previous, shown and next weeks in a row, one page apart. The
    /// neighbours draw from the weeks already read around this one (a
    /// skeleton otherwise), so a swipe shows the next week as it comes in.
    private var pager: some View {
        let page = gridWidth + Self.weekGap
        return ZStack(alignment: .topLeading) {
            ForEach([-1, 0, 1], id: \.self) { slot in
                let start = Calendar.tokyo.date(byAdding: .day, value: 7 * slot, to: monday) ?? monday
                grid(start, week: model.timetableWeeks[start])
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

    private static let columnSpacing: CGFloat = 3
    private static let periodWidth: CGFloat = 26

    private func grid(_ start: Date, week: TimetablePage?) -> some View {
        let axis = week?.axis ?? self.axis
        let rowHeight = self.rowHeight(axis)
        let height = rowHeight * CGFloat(axis?.length ?? 12.5)
        let days = days(from: start)
        return VStack(spacing: Theme.space3) {
            // The weekday group steps to the weeks a swipe turns to. The
            // pager hides its neighbours from accessibility.
            HStack(spacing: Self.columnSpacing) {
                Color.clear.frame(width: Self.periodWidth, height: 1)
                ForEach(days, id: \.self) { day in dayHeader(day).frame(maxWidth: .infinity) }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height in
                if start == monday { weekdayRowHeight = height }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(weekDateRange(from: start))
            .accessibilityAdjustableAction { direction in
                switch direction {
                case .increment: turn(1)
                case .decrement: turn(-1)
                @unknown default: break
                }
            }
            .accessibilityAction(named: Text(t("today.previousWeek"))) { turn(-1) }
            .accessibilityAction(named: Text(t("today.nextWeek"))) { turn(1) }
            HStack(alignment: .top, spacing: Self.columnSpacing) {
                periodColumn(axis, rowHeight: rowHeight).frame(width: Self.periodWidth, height: height, alignment: .top)
                ForEach(days, id: \.self) { day in
                    dayColumn(day, week: week, axis: axis, rowHeight: rowHeight).frame(maxWidth: .infinity).frame(height: height)
                }
            }
        }
    }

    private func dayHeader(_ day: Date) -> some View {
        let parts = Calendar.tokyo.dateComponents([.weekday, .day], from: day)
        let today = AppClock.isToday(day)
        return VStack(spacing: Theme.space1) {
            Text(Format.weekdays[(parts.weekday ?? 1) - 1])
                .font(.caption)
                .foregroundStyle(Theme.muted)
            Text("\(parts.day ?? 0)")
                .font(.headline.monospacedDigit())
                .foregroundStyle(today ? Theme.accentInk : Theme.ink)
                .frame(width: 30, height: 30)
                .background(today ? Theme.accent : .clear, in: Circle())
        }
    }

    /// Period numbers at their rows; each block's start time under its first
    /// period and its end time under its last.
    private func periodColumn(_ axis: TimetableAxis?, rowHeight: CGFloat) -> some View {
        ZStack(alignment: .top) {
            ForEach(axis?.rows ?? [], id: \.top) { row in
                if let periods = row.periods, periods.count == 2 {
                    let first = Int(periods[0])
                    let last = max(first, Int(periods[1]))
                    ForEach(first...last, id: \.self) { period in
                        periodLabel(period, row: row, first: period == first, last: period == last)
                            .padding(.top, (row.top + Double(period - first)) * rowHeight)
                            .frame(maxHeight: .infinity, alignment: .top)
                    }
                }
            }
        }
    }

    private func periodLabel(_ period: Int, row: AxisRow, first: Bool, last: Bool) -> some View {
        VStack(spacing: 0) {
            Text("\(period)").font(.subheadline.weight(.semibold)).foregroundStyle(Theme.ink)
            if first { periodTime(row.startTime) }
            if last { periodTime(row.endTime) }
        }
        .frame(maxWidth: .infinity)
    }

    private func periodTime(_ time: String) -> some View {
        Text(time.replacingOccurrences(of: "^0", with: "", options: .regularExpression))
            .font(.tick.monospacedDigit())
            .foregroundStyle(Theme.muted)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
    }

    private func agenda(_ day: Date, in week: TimetablePage?) -> DatedAgenda? {
        let civil = AppModel.civil(day)
        return week?.agendas.first { $0.date == civil }
    }

    private func dayColumn(_ day: Date, week: TimetablePage?, axis: TimetableAxis?, rowHeight: CGFloat) -> some View {
        let agenda = agenda(day, in: week)
        let today = AppClock.isToday(day)
        let blocks = agenda?.occurrences ?? []
        let holiday = agenda?.noClasses == true
        let shape = RoundedRectangle(cornerRadius: Theme.radiusColumn, style: .continuous)
        // A day without classes is a flat grey column; stripes belong to the
        // classes that do not take place.
        return ZStack(alignment: .top) {
            shape.fill(holiday ? Theme.mix(Theme.muted, 0.08, into: Theme.surface) : Theme.surface)
            if let axis { RowRules(axis: axis, rowHeight: rowHeight).clipShape(shape) }
            if week == nil {
                skeleton(day, rowHeight: rowHeight).clipShape(shape)
            }
            if let axis {
                GeometryReader { column in
                    emptySlotTargets(day: day, axis: axis, rowHeight: rowHeight)
                    ForEach(blocks, id: \.key) { block in
                        // Core's grid: a block timed inside periods fills the
                        // periods it touches, overlapping blocks share lanes.
                        let top = axis.offset(block.grid?.startTime ?? block.startTime) * rowHeight
                        let bottom = axis.offset(block.grid?.endTime ?? block.endTime) * rowHeight
                        let lanes = CGFloat(block.grid?.lanes ?? 1)
                        let width = column.size.width / lanes
                        blockView(
                            block, height: max(bottom - top - 4, 24), narrow: lanes > 1,
                            isLocked: model.isLockedCourse(block.courseId),
                            openExam: { examDetails = TimetableExamSelection(block: $0) },
                            editEvent: { target in Task { await openEditEvent(target, in: week) } },
                            deleteEvent: { target in Task { _ = await model.deleteWeeklyEvent(target.id) } },
                            editCourse: { courseId in Task { await openEditCourse(courseId) } },
                            deleteCourse: { courseId in Task { _ = await model.deleteManualCourse(courseId) } }
                        )
                            .frame(width: width)
                            // Placed by layout, not by offset, so where a block
                            // is drawn is where it answers a tap.
                            .padding(.leading, width * CGFloat(block.grid?.lane ?? 0))
                            .padding(.top, top + 2)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    }
                }
                if today { NowLine(axis: axis, rowHeight: rowHeight) }
            }
        }
    }

    /// Grey stand-ins for a week not read yet, two blocks a day at rows that
    /// shift by weekday so the grid does not read as a real timetable.
    private func skeleton(_ day: Date, rowHeight: CGFloat) -> some View {
        let weekday = Calendar.tokyo.component(.weekday, from: day)
        return ZStack(alignment: .topLeading) {
            ForEach([weekday % 3 * 2, weekday % 3 * 2 + 4], id: \.self) { row in
                RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous)
                    .fill(Theme.surface2)
                    .frame(height: max(rowHeight * 2 - 4, 24))
                    .padding(.horizontal, Theme.space1)
                    .padding(.top, CGFloat(row) * rowHeight + 2)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .transition(.opacity)
        .accessibilityHidden(true)
    }

    /// Transparent long-press targets for each period band in a day column,
    /// drawn beneath `ForEach(blocks)` so existing blocks keep their own tap
    /// and context-menu gestures.
    @ViewBuilder
    private func emptySlotTargets(day: Date, axis: TimetableAxis, rowHeight: CGFloat) -> some View {
        let isoWeekday = AppModel.isoWeekday(of: day)
        ForEach(axis.rows.filter { $0.periods != nil }, id: \.top) { row in
            let top = row.top * rowHeight
            let slotHeight = max((row.bottom - row.top) * rowHeight, 24)
            Color.clear
                .contentShape(Rectangle())
                .frame(maxWidth: .infinity)
                .frame(height: slotHeight)
                .onLongPressGesture(minimumDuration: 0.35) {
                    longPressTick += 1
                    openNewEvent(date: AppModel.civil(day), day: isoWeekday, start: row.startTime, end: row.endTime)
                }
                .padding(.top, top)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var periodPresets: [(label: String, start: String, end: String)] {
        guard let axis else {
            return [
                ("1–2", "08:50", "10:30"), ("3–4", "10:45", "12:25"),
                ("5–6", "13:30", "15:10"), ("7–8", "15:25", "17:05"),
                ("9–10", "17:15", "18:55"),
            ]
        }
        return axis.rows.compactMap { row in
            guard let p = row.periods, p.count == 2 else { return nil }
            let label = p[0] == p[1] ? "\(p[0])" : "\(p[0])–\(p[1])"
            return (label, row.startTime, row.endTime)
        }
    }

    private func resolveTermId() -> String {
        shownTerm ?? model.currentTerm ?? year?.quarters.first?.term
            ?? "\(Calendar.tokyo.component(.year, from: monday))-1Q"
    }

    private func openNewEvent(date: String, day: Int, start: String, end: String) {
        eventSheet = TimetableEventDraft(
            kind: .event,
            existingId: nil,
            termId: resolveTermId(),
            title: "",
            room: "",
            days: [min(max(day, 1), 5)],
            date: date,
            eventRepeat: .weekly,
            courseScheduleMode: .weekly,
            datedSessions: [],
            startTime: start,
            endTime: end,
            color: nil
        )
    }

    private func openEditEvent(_ block: Occurrence, in week: TimetablePage?) async {
        let record = await model.eventRecord(block.id)
        let isOneTime = record?.date != nil
        let matchedDays: [Int]
        if let record, !record.days.isEmpty {
            matchedDays = record.days
        } else {
            matchedDays = (week?.agendas ?? []).compactMap { agenda in
                guard agenda.occurrences.contains(where: { $0.kind == .event && $0.id == block.id }),
                      let date = AppModel.date(agenda.date + "T00:00:00+09:00")
                else { return nil }
                return AppModel.isoWeekday(of: date)
            }
        }
        let fallbackDay = AppModel.date(block.date + "T00:00:00+09:00").map(AppModel.isoWeekday(of:)) ?? 1
        let termId = record?.termId ?? block.termId ?? resolveTermId()
        eventSheet = TimetableEventDraft(
            kind: .event,
            existingId: block.id,
            termId: termId,
            title: block.title,
            room: block.room,
            days: Set(matchedDays.isEmpty ? [fallbackDay] : matchedDays),
            date: record?.date ?? block.date,
            eventRepeat: isOneTime ? .oneTime : .weekly,
            courseScheduleMode: .weekly,
            datedSessions: [],
            startTime: block.startTime,
            endTime: block.endTime,
            color: block.color
        )
    }

    private func openEditCourse(_ courseId: String) async {
        guard let record = await model.manualCourseRecord(courseId) else { return }
        let termId = record.termId.isEmpty ? resolveTermId() : record.termId
        let mode: TimetableEventDraft.CourseScheduleMode
        var days: Set<Int> = [1]
        var start = "13:30"
        var end = "15:10"
        var dated: [AppModel.DatedCourseSession] = []
        switch record.schedule {
        case let .weekly(d, s, e):
            mode = .weekly
            days = Set(d.isEmpty ? [1] : d)
            start = s
            end = e
        case let .dated(sessions):
            mode = .dated
            dated = sessions
            if let first = sessions.first {
                start = first.startTime
                end = first.endTime
            }
        case .unscheduled:
            mode = .unscheduled
        }
        eventSheet = TimetableEventDraft(
            kind: .course,
            existingId: courseId,
            termId: termId,
            title: record.title,
            room: record.room,
            days: days,
            date: dated.first?.date ?? AppModel.civil(monday),
            eventRepeat: .weekly,
            courseScheduleMode: mode,
            datedSessions: dated,
            startTime: start,
            endTime: end,
            color: record.color
        )
    }

    func isCurrent(_ block: Occurrence) -> Bool {
        guard let today = model.today, today.phase == .inClass, let hero = today.hero else { return false }
        return hero.occurrence.key == block.key
    }

    static func monday(of date: Date) -> Date {
        let calendar = Calendar.tokyo
        let start = calendar.startOfDay(for: date)
        let weekday = calendar.component(.weekday, from: start)
        // Saturday and Sunday look ahead to the coming week.
        let offset = weekday == 1 ? 1 : weekday == 7 ? 2 : 2 - weekday
        return calendar.date(byAdding: .day, value: offset, to: start) ?? start
    }
}

/// One rule after each teaching block (1–2, 3–4, …), never inside one, so a
/// two-period class is not cut in half; the lunch band is shaded.
private struct RowRules: View {
    let axis: TimetableAxis
    let rowHeight: CGFloat

    var body: some View {
        Canvas { context, size in
            var rules = Path()
            for row in axis.rows {
                let top = row.top * rowHeight
                let bottom = row.bottom * rowHeight
                if row.periods == nil {
                    context.fill(Path(CGRect(x: 0, y: top, width: size.width, height: bottom - top)), with: .color(Theme.surface2))
                } else if bottom < size.height - 1 {
                    rules.move(to: CGPoint(x: 0, y: bottom))
                    rules.addLine(to: CGPoint(x: size.width, y: bottom))
                }
            }
            context.stroke(rules, with: .color(Theme.line), lineWidth: 1)
        }
        .allowsHitTesting(false)
    }
}

/// The current time across today's column, moving with the clock.
private struct NowLine: View {
    let axis: TimetableAxis
    let rowHeight: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            if let offset = axis.now(AppClock.at(context.date)) {
                HStack(spacing: 0) {
                    Circle().fill(Theme.danger).frame(width: 8, height: 8)
                    Rectangle().fill(Theme.danger).frame(height: 2)
                }
                .padding(.top, offset * rowHeight - 4)
                .frame(maxHeight: .infinity, alignment: .top)
                .animation(reduceMotion ? nil : .smooth(duration: Theme.motionSlow), value: offset)
            }
        }
        .allowsHitTesting(false)
    }
}
