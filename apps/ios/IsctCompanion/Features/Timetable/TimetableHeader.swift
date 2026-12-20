import IsctCore
import SwiftUI
import TipKit

/// The week chip, 今日 and the quarter export above the week's date range,
/// which rolls on one line across the full width. Weeks change by swiping the
/// grid; the chip and the range open the week picker.
struct TimetableHeader: View, Equatable {
    let monday: Date
    /// The days from Monday the week shows.
    let days: Int
    let year: TimetableYear?
    /// The shown week's quarter; none between quarters.
    let exportTerm: String?
    let atThisWeek: Bool
    let openPicker: () -> Void
    let toToday: () -> Void
    /// Opens a new weekly event for today.
    let addEvent: () -> Void
    @Environment(\.exportCalendar) private var exportCalendar

    /// Its closures reach the screen's state, not values.
    static func == (a: TimetableHeader, b: TimetableHeader) -> Bool {
        a.monday == b.monday && a.days == b.days && a.year == b.year && a.exportTerm == b.exportTerm
            && a.atThisWeek == b.atThisWeek
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            // One row: the chip takes what the actions leave and shrinks or
            // truncates a label that does not fit, so the export stays at the
            // trailing edge.
            HStack(spacing: Theme.space4) {
                weekPicker
                Spacer(minLength: 0)
                actions.fixedSize()
            }
            Button(action: openPicker) {
                Text(weekDateRange(from: monday, days: days))
                    .font(.largeTitle.bold().monospacedDigit())
                    .foregroundStyle(Theme.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .countingFigure(monday, down: false)
            }
            .buttonStyle(.plain)
            .accessibilityHint(t("timetable.chooseAWeek"))
            // Over the grid so the tip does not take space from the timetable.
            .popoverTip(TimetableMarkTip(), arrowEdge: .top)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.top, Theme.space6)
    }

    private var weekPicker: some View {
        Button(action: openPicker) {
            chipLabel(chipTitle(year?.weeks.first { $0.monday == AppModel.civil(monday) }))
        }
        .buttonStyle(.plain)
        .accessibilityHint(t("timetable.chooseAWeek"))
    }

    /// One line, so the chip keeps its height whichever week it names.
    private func chipLabel(_ title: String) -> some View {
        Label(title, systemImage: "calendar")
            .font(.footnote.weight(.semibold))
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .foregroundStyle(Theme.accent)
            .padding(.horizontal, Theme.space5)
            .padding(.vertical, Theme.space3)
            .background(Theme.accentSoft, in: Capsule())
    }

    /// "3Q 第 2 週", from Core's week list; between quarters, 休み. The year
    /// shows only for a week the calendar does not name, so the chip is never
    /// empty; the picker's title names the year.
    private func chipTitle(_ week: TimetableWeek?) -> String {
        guard let year else { return t("common.timetable") }
        return week.flatMap { WeekPicker.label($0, in: year) } ?? t("timetable.academicYear", ["year": String(year.year)])
    }

    private var actions: some View {
        HStack(spacing: Theme.space4) {
            Button(action: toToday) {
                Text(t("common.today"))
                    .font(.subheadline.weight(.semibold))
            }
            .buttonStyle(CapsuleButtonStyle(level: .secondary))
            .disabled(atThisWeek)
            .opacity(atThisWeek ? 0.35 : 1)
            .accessibilityLabel(t("timetable.backToThisWeek"))
            Button(action: addEvent) {
                Image(systemName: "plus")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Theme.accent)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
            }
            .accessibilityLabel(t("courses.newWeeklyEvent"))
            // Shown but disabled for a week outside a quarter, so its place
            // stays and 今日 never moves.
            Menu {
                if let exportTerm {
                    Section(CalendarExportPick.title(exportTerm)) {
                        Button(t("common.coursesOnly"), systemImage: "calendar") { exportCalendar(exportTerm, .courses) }
                        Button(t("common.coursesWeeklyEvents"), systemImage: "calendar.badge.plus") { exportCalendar(exportTerm, .coursesAndEvents) }
                    }
                }
            } label: {
                Image(systemName: "square.and.arrow.up")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(exportTerm == nil ? Theme.muted : Theme.accent)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
            }
            .disabled(exportTerm == nil)
            .accessibilityLabel(t("common.exportICS"))
        }
    }
}

/// Monday to the week's last shown day: Friday, or a weekend day the week
/// shows (`days` from Monday).
func weekDateRange(from monday: Date, days: Int = 5) -> String {
    let last = Calendar.tokyo.date(byAdding: .day, value: days - 1, to: monday) ?? monday
    return "\(Format.shownDate(monday)) – \(Format.shownDate(last))"
}
