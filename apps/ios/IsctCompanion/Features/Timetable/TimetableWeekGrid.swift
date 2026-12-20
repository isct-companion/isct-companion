import IsctCore
import SwiftUI

extension EnvironmentValues {
    /// How far the shown week's days have scrolled past Monday. Set around
    /// a week rather than passed in, so a scroll frame redraws only the
    /// strips that move, not the week.
    @Entry var timetableDayShift: CGFloat = 0
}

/// One week of the pager: the period column stays, the day columns beside it
/// scroll by `timetableDayShift` when the week has more days than one screen
/// shows. Equal by what it draws, so a frame of a swipe, which only moves the
/// weeks, re-runs none of their bodies or layout; its closures are left out
/// of the comparison because they reach the screen's state, not values.
struct WeekGrid: View, Equatable {
    let start: Date
    let week: TimetablePage?
    let axis: TimetableAxis?
    let rowHeight: CGFloat
    let columnWidth: CGFloat
    /// Space the day columns share beside the period column.
    let dayArea: CGFloat
    /// How far the days scroll: the columns past one screen's worth.
    let maxShift: CGFloat
    /// The day the grid marks as today.
    let today: Date
    /// The block of the class in progress.
    let current: String?
    let openExam: (Occurrence) -> Void
    let openEvent: (Occurrence) -> Void
    let addEvent: (Date, Data?) -> Void
    let turn: (Int) -> Void
    let weekdayRow: (CGFloat) -> Void

    static func == (a: WeekGrid, b: WeekGrid) -> Bool {
        a.start == b.start && a.week == b.week && a.axis == b.axis && a.rowHeight == b.rowHeight
            && a.columnWidth == b.columnWidth && a.dayArea == b.dayArea && a.maxShift == b.maxShift
            && a.today == b.today && a.current == b.current
    }

    static let columnSpacing: CGFloat = 3
    static let periodWidth: CGFloat = 26

    /// The days from Monday a week shows: Core's, five until it is read.
    static func length(_ week: TimetablePage?) -> Int { week?.agendas.count ?? 5 }

    private var days: [Date] {
        (0..<Self.length(week)).compactMap { Calendar.tokyo.date(byAdding: .day, value: $0, to: start) }
    }

    var body: some View {
        let height = rowHeight * CGFloat(axis?.length ?? 12.5)
        let days = days
        let strip = DayStrip(limit: maxShift, width: dayArea)
        VStack(spacing: Theme.space3) {
            // The weekday group steps to the weeks a swipe turns to. The
            // pager hides its neighbours from accessibility.
            HStack(spacing: Self.columnSpacing) {
                Color.clear.frame(width: Self.periodWidth, height: 1)
                HStack(spacing: Self.columnSpacing) {
                    ForEach(days, id: \.self) { day in dayHeader(day).frame(width: columnWidth) }
                }
                .modifier(strip)
            }
            // Every week's weekday row is as tall; the screen keeps one, so
            // which week is shown is not part of a week and a turn redraws none.
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { weekdayRow($0) }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(weekDateRange(from: start, days: days.count))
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
                periodColumn.frame(width: Self.periodWidth, height: height, alignment: .top)
                HStack(alignment: .top, spacing: Self.columnSpacing) {
                    ForEach(days, id: \.self) { day in
                        dayColumn(day).frame(width: columnWidth, height: height)
                    }
                }
                .modifier(strip)
            }
        }
    }

    private func dayHeader(_ day: Date) -> some View {
        let parts = Calendar.tokyo.dateComponents([.weekday, .day], from: day)
        let isToday = Calendar.tokyo.isDate(day, inSameDayAs: today)
        return VStack(spacing: Theme.space1) {
            Text(Format.weekdays[(parts.weekday ?? 1) - 1])
                .font(.caption)
                .foregroundStyle(Theme.muted)
            Text("\(parts.day ?? 0)")
                .font(.headline.monospacedDigit())
                .foregroundStyle(isToday ? Theme.accentInk : Theme.ink)
                .frame(width: 30, height: 30)
                .background(isToday ? Theme.accent : .clear, in: Circle())
        }
    }

    /// Period numbers at their rows; each block's start time under its first
    /// period and its end time under its last.
    private var periodColumn: some View {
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
        Text(Self.clock(time))
            .font(.tick.monospacedDigit())
            .foregroundStyle(Theme.muted)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
    }

    /// "09:30" as 9:30, as the period column writes times.
    static func clock(_ time: String) -> String {
        time.hasPrefix("0") ? String(time.dropFirst()) : time
    }

    private func dayColumn(_ day: Date) -> some View {
        let civil = AppModel.civil(day)
        let agenda = week?.agendas.first { $0.date == civil }
        let blocks = agenda?.occurrences ?? []
        let holiday = agenda?.noClasses == true
        let shape = RoundedRectangle(cornerRadius: Theme.radiusColumn, style: .continuous)
        // A day without classes is a flat grey column; stripes belong to the
        // classes that do not take place.
        return ZStack(alignment: .top) {
            shape.fill(holiday ? Theme.mix(Theme.muted, 0.08, into: Theme.surface) : Theme.surface)
            if let axis { RowRules(axis: axis, rowHeight: rowHeight).clipShape(shape) }
            if week == nil {
                skeleton(day).clipShape(shape)
            }
            if let axis {
                emptyCells(day, axis: axis)
                GeometryReader { column in
                    ForEach(blocks, id: \.key) { block in
                        // Core's grid: a block timed inside periods fills the
                        // periods it touches, overlapping blocks share lanes.
                        let top = axis.offset(block.grid?.startTime ?? block.startTime) * rowHeight
                        let bottom = axis.offset(block.grid?.endTime ?? block.endTime) * rowHeight
                        let lanes = CGFloat(block.grid?.lanes ?? 1)
                        let width = column.size.width / lanes
                        blockView(block, height: max(bottom - top - 4, 24), narrow: lanes > 1)
                            .frame(width: width)
                            // Placed by layout, not by offset, so where a block
                            // is drawn is where it answers a tap.
                            .padding(.leading, width * CGFloat(block.grid?.lane ?? 0))
                            .padding(.top, top + 2)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    }
                }
                if Calendar.tokyo.isDate(day, inSameDayAs: today) { NowLine(axis: axis, rowHeight: rowHeight) }
            }
        }
    }

    /// One cell per teaching block under the classes: a long press adds a
    /// weekly event there, as a right click on the desktop timetable does.
    private func emptyCells(_ day: Date, axis: TimetableAxis) -> some View {
        ZStack(alignment: .top) {
            ForEach(axis.rows.filter { $0.periods?.count == 2 }, id: \.top) { row in
                Color.clear
                    .frame(height: CGFloat(row.bottom - row.top) * rowHeight)
                    .contentShape(.rect)
                    .contextMenu {
                        Button(t("timetable.addWeeklyEventHere"), systemImage: "calendar.badge.plus") {
                            addEvent(day, row.periods)
                        }
                    }
                    .padding(.top, CGFloat(row.top) * rowHeight)
                    .frame(maxHeight: .infinity, alignment: .top)
            }
        }
    }

    /// Grey stand-ins for a week not read yet, two blocks a day at rows that
    /// shift by weekday so the grid does not read as a real timetable.
    private func skeleton(_ day: Date) -> some View {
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
}

/// The day columns of a week, clipped to the space beside the period column
/// and moved by the shift. An edge with more days past it fades a little, so
/// the days out of view read as there.
private struct DayStrip: ViewModifier {
    let limit: CGFloat
    let width: CGFloat
    @Environment(\.timetableDayShift) private var environmentShift

    private static let fade = Theme.space6

    func body(content: Content) -> some View {
        let shift = min(environmentShift, limit)
        content
            .offset(x: -shift)
            .frame(width: width, alignment: .leading)
            .clipped()
            // Days scrolled out of view take no touches over the period column.
            .contentShape(Rectangle())
            .mask {
                HStack(spacing: 0) {
                    LinearGradient(colors: [.black.opacity(0.3), .black], startPoint: .leading, endPoint: .trailing)
                        .frame(width: shift > 0.5 ? Self.fade : 0)
                    Color.black
                    LinearGradient(colors: [.black, .black.opacity(0.3)], startPoint: .leading, endPoint: .trailing)
                        .frame(width: shift < limit - 0.5 ? Self.fade : 0)
                }
            }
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
