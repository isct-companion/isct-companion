import Foundation
import IsctCore
import SwiftUI

/// Text formatting of Core's timestamps. Urgency (`tone`) comes from Core; the
/// shell only turns times into words, in the UI language.
enum Format {

    static func date(_ raw: String?) -> Date? {
        raw.flatMap(AppModel.date)
    }

    /// A complete Tokyo date followed by the localized weekday.
    static func dayTitle(_ civil: String) -> String {
        civilDate(civil).map(dayTitle) ?? ""
    }

    private static func dayTitle(_ date: Date) -> String {
        "\(shownDate(date)) (\(weekday(date)))"
    }

    /// A complete Tokyo date as it is shown, `2026/11/29`: slashes, so a dash
    /// only ever joins a range. Stored and compared dates stay ISO
    /// (`AppModel.civil`).
    static func shownDate(_ date: Date) -> String {
        shownDate(AppModel.civil(date))
    }

    /// `2026/11/29` from a civil date, `2026/11` from a civil month.
    static func shownDate(_ civil: String) -> String {
        civil.replacingOccurrences(of: "-", with: "/")
    }

    /// Short weekday names from Sunday, as Core numbers days (`日`, `Sun`, `周日`).
    static var weekdays: [String] {
        let formatter = DateFormatter()
        formatter.locale = Localizer.shared.locale
        return formatter.shortStandaloneWeekdaySymbols
    }

    private static func weekday(_ date: Date) -> String {
        let locale = Localizer.shared.locale
        let key = locale.identifier
        formatterLock.lock()
        defer { formatterLock.unlock() }
        if let formatter = formatters[key] { return formatter.string(from: date) }
        let formatter = DateFormatter()
        formatter.locale = locale
        formatter.timeZone = .tokyo
        formatter.setLocalizedDateFormatFromTemplate("EEE")
        formatters[key] = formatter
        return formatter.string(from: date)
    }

    private nonisolated(unsafe) static var formatters: [String: DateFormatter] = [:]
    private static let formatterLock = NSLock()

    static func civilDate(_ civil: String) -> Date? {
        let parts = civil.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return Calendar.tokyo.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2]))
    }

    /// `3Q` from a term id such as `2026-3Q`.
    static func quarter(_ term: String) -> String {
        term.split(separator: "-").last.map(String.init) ?? term
    }

    /// `HH:MM` in Tokyo time.
    static func time(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }

    /// `13:30` as a time today in Tokyo, for a form's time picker.
    static func timeToday(_ clock: String) -> Date? {
        let parts = clock.split(separator: ":").compactMap { Int($0) }
        guard parts.count == 2 else { return nil }
        return Calendar.tokyo.date(bySettingHour: parts[0], minute: parts[1], second: 0, of: AppClock.now)
    }

    /// A picker's time as Core stores it, `HH:mm` in Tokyo.
    static func clockTime(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }

    /// When something waited for comes: `14:05`, with its day once that is
    /// more than half a day away.
    static func clock(_ raw: String?, now: Date = AppClock.now) -> String? {
        guard let at = date(raw) else { return nil }
        return abs(at.timeIntervalSince(now)) > 12 * 3_600 ? "\(dayTitle(at)) \(time(at))" : time(at)
    }

    /// `今日 23:59`, `Tomorrow 23:59`, `2026/10/18 (Sun) 23:59`
    static func due(_ raw: String?, now: Date = AppClock.now) -> String {
        guard let due = date(raw) else { return t("common.noDeadline") }
        let calendar = Calendar.tokyo
        let time = self.time(due)
        if calendar.isDate(due, inSameDayAs: now) { return t("format.todayTime", ["time": time]) }
        if let tomorrow = calendar.date(byAdding: .day, value: 1, to: now), calendar.isDate(due, inSameDayAs: tomorrow) {
            return t("format.tomorrowTime", ["time": time])
        }
        return "\(dayTitle(due)) \(time)"
    }

    /// Minutes until `date`, rounded up so "1 min left" lasts until the minute.
    static func minutes(until date: Date, now: Date) -> Int {
        Int((date.timeIntervalSince(now) / 60).rounded(.up))
    }

    static func countdown(_ display: TaskDeadlineView) -> String {
        let duration = display.units.map { component in
            let key = switch component.unit {
            case .days: "format.durationDays"
            case .hours: "format.durationHours"
            case .minutes: "format.countdownMinutes"
            case .seconds: "format.countdownSeconds"
            }
            let count = component.count.formatted(.number.locale(Localizer.shared.locale))
            return t(key, ["count": count])
        }.joined(separator: " ")
        return t(display.state == .overdue ? "deadlineText.durationAgo" : "format.countdownRemaining", ["duration": duration])
    }

    /// `3–4限`, `Periods 3–4`
    static func periods<Periods: Collection>(_ value: Periods?) -> String? where Periods.Element == UInt8 {
        guard let value, value.count == 2, let first = value.first, let last = value.dropFirst().first else { return nil }
        return t("format.periodsRange", ["range": first == last ? "\(first)" : "\(first)–\(last)"])
    }
}

/// The one tag (slotledger `approach/chip-variants`): soft by default, an
/// outline (a quiz), or solid (an exam only), in a role's colours.
struct Tag: View {
    enum Style { case soft, outline, solid }
    let text: String
    var style: Style = .soft
    /// The role's strong colour and its soft fill.
    var ink: Color = Theme.accent
    var fill: Color = Theme.accentSoft
    var fitsWidth = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous)
        Text(text)
            .font(.block.monospacedDigit())
            .lineLimit(1)
            .foregroundStyle(style == .solid ? Theme.onSolid : ink)
            .padding(.horizontal, Theme.space3)
            .padding(.vertical, Theme.space1)
            .background {
                switch style {
                case .soft: shape.fill(fill)
                case .solid: shape.fill(ink)
                case .outline: shape.strokeBorder(ink, lineWidth: 1)
                }
            }
            .fixedSize(horizontal: !fitsWidth, vertical: true)
    }
}

/// Deadline chip: one per row, coloured by Core's tone.
struct DeadlineChip: View {
    let item: DeadlineItem

    var body: some View {
        AssignmentDeadlineTag(deadline: item.deadline, state: item.state, finished: item.finished, grade: item.grade)
    }

    static func colors(_ tone: String) -> (Color, Color) {
        switch tone {
        case "past", "urgent": return (Theme.danger, Theme.dangerSoft)
        case "soon": return (Theme.warn, Theme.warnSoft)
        case "done": return (Theme.ok, Theme.okSoft)
        default: return (Theme.muted, Theme.surface2)
        }
    }
}

struct AssignmentDeadlineTag: View {
    let deadline: TaskDeadlineView?
    let state: AssignmentState
    let finished: Bool
    let grade: String?
    @Environment(AppModel.self) private var model
    @State private var visible = true
    @State private var display: TaskDeadlineView?

    var body: some View {
        let current = display?.at == deadline?.at ? display ?? deadline : deadline
        let (ink, fill) = DeadlineChip.colors(finished ? "done" : current?.countdownTone ?? "normal")
        Tag(text: label(current), ink: ink, fill: fill)
            .onScrollVisibilityChange(threshold: 0.01) { visible = $0 }
            .onChange(of: [deadline?.at, deadline?.nextChangeAt]) { display = nil }
            .onDeadline(finished || !visible ? nil : current?.nextChangeAt) {
                guard let at = current?.at, let updated = await model.deadlineDisplay(at: at), !Task.isCancelled else { return }
                display = updated
            }
    }

    private func label(_ current: TaskDeadlineView?) -> String {
        if state == .done { return t("common.done") }
        if finished { return grade ?? t("common.submitted") }
        return current.map(Format.countdown) ?? t("common.noDeadline")
    }
}

/// Small text tag (`Today`, `Material`, `Graded`).
struct TagChip: View {
    let text: String
    var ink: Color = Theme.accent
    var fill: Color = Theme.accentSoft
    var body: some View { Tag(text: text, ink: ink, fill: fill) }
}

/// Core's `ExamConflict` on an exam row: the published exam changed after the
/// user corrected it, or left the timetable. The exam's form settles it (`ExamSheet`).
struct ExamConflictLabel: View {
    let conflict: ExamConflict

    var body: some View {
        ConflictLabel(text: conflict.removed ? t("exam.noLongerInThePublished") : t("common.timetableChanged"))
            .lineLimit(1)
    }
}

/// The school changed something after the person set their own.
struct ConflictLabel: View {
    let text: String

    var body: some View {
        Label(text, systemImage: "exclamationmark.circle.fill")
            .font(.caption.weight(.semibold))
            .foregroundStyle(Theme.warn)
    }
}

func roomChangedText(_ conflict: RoomConflict) -> String {
    t("courses.roomChangedBySchool", ["room": conflict.room, "school": conflict.schoolRoom])
}

/// Assignment row: course square, title, course · due, one chip.
struct DeadlineRow: View {
    let item: DeadlineItem
    var now: Date
    var showsCourse = true

    var body: some View {
        HStack(spacing: Theme.rowGap) {
            CourseSquare(color: item.color)
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(item.title)
                    .font(.body)
                    .foregroundStyle(item.finished ? Theme.muted : Theme.ink)
                    .lineLimit(2)
                Text(subtitle)
                    .font(.subheadline)
                    .foregroundStyle(Theme.muted)
                    .lineLimit(1)
            }
            Spacer(minLength: Theme.space4)
            DeadlineChip(item: item)
        }
        .padding(.vertical, Theme.rowY)
        .padding(.horizontal, Theme.rowX)
        .contentShape(Rectangle())
    }

    private var subtitle: String {
        let due = Format.due(item.dueAt, now: now)
        // The deadline leads: a long course name truncates, the date must not.
        guard showsCourse, let course = item.courseTitle else { return due }
        return "\(due) · \(course)"
    }
}
