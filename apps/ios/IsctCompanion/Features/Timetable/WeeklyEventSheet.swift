import IsctCore
import SwiftUI

/// A new weekly personal event, in the fields the desktop's event editor
/// sends to `saveEvent`. Without a colour Core picks one.
struct WeeklyEventDraft: Encodable {
    var title = ""
    var room = ""
    /// 1 = Monday … 5 = Friday, as Core numbers weekdays.
    var days: [Int]
    var startTime: String
    var endTime: String
}

/// Where a new event starts: the weekday and period band long-pressed on the
/// timetable, or what `+` picks.
struct NewEventSlot: Identifiable {
    let id = UUID()
    let term: String
    let day: Int
    let startTime: String
    let endTime: String
}

/// New weekly event: the one timetable editor on mobile
/// (`approach/course-editing-desktop-only`). Period chips fill the time from
/// Core's axis; Core validates the event and gives it a colour.
struct WeeklyEventSheet: View {
    let slot: NewEventSlot
    let periods: [AxisRow]
    let done: () -> Void
    @Environment(AppModel.self) private var model
    @State private var title = ""
    @State private var room = ""
    @State private var days: Set<Int>
    @State private var start: Date
    @State private var end: Date
    @State private var busy = false
    /// Why the last save failed, read from the model's problem.
    @State private var failure: String?

    init(slot: NewEventSlot, periods: [AxisRow], done: @escaping () -> Void) {
        self.slot = slot
        self.periods = periods
        self.done = done
        _days = State(initialValue: [slot.day])
        _start = State(initialValue: Self.time(slot.startTime))
        _end = State(initialValue: Self.time(slot.endTime))
    }

    private var problem: String? {
        if days.isEmpty { return t("courses.pickAtLeastOneWeekday") }
        if Self.clock(start) >= Self.clock(end) { return t("courses.theEventMustEndAfter") }
        return nil
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("courses.title"), text: $title, prompt: Text("研究室ゼミ"))
                    TextField(t("common.room"), text: $room)
                } header: {
                    Text(slot.term.replacingOccurrences(of: "-", with: " "))
                }
                Section(t("courses.everyWeekOn")) { weekdays }
                Section {
                    if !periods.isEmpty { periodChips }
                    DatePicker(t("courses.starts"), selection: $start, displayedComponents: .hourAndMinute)
                    DatePicker(t("courses.ends"), selection: $end, displayedComponents: .hourAndMinute)
                } footer: {
                    if let problem = problem ?? failure {
                        Text(problem).foregroundStyle(Theme.danger)
                    }
                }
            }
            .environment(\.timeZone, .tokyo)
            .navigationTitle(t("courses.newWeeklyEvent"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel"), action: done).disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) { Task { await save() } }
                        .disabled(busy || problem != nil || title.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
    }

    private var weekdays: some View {
        HStack(spacing: Theme.space2) {
            ForEach(1...5, id: \.self) { day in
                let on = days.contains(day)
                Button {
                    if on { days.remove(day) } else { days.insert(day) }
                } label: {
                    Text(Format.weekdays[day])
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Theme.space3)
                }
                .buttonStyle(CapsuleButtonStyle(level: on ? .primary : .secondary))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
    }

    private var periodChips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Theme.space2) {
                ForEach(periods, id: \.top) { row in
                    let on = Self.clock(start) == row.startTime && Self.clock(end) == row.endTime
                    Button {
                        start = Self.time(row.startTime)
                        end = Self.time(row.endTime)
                    } label: {
                        Text(Self.label(row))
                            .font(.caption.weight(.semibold).monospacedDigit())
                            .padding(.horizontal, Theme.space4)
                            .padding(.vertical, Theme.space2)
                    }
                    .buttonStyle(CapsuleButtonStyle(level: on ? .primary : .secondary))
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
        }
    }

    private func save() async {
        busy = true
        defer { busy = false }
        let draft = WeeklyEventDraft(
            title: title.trimmingCharacters(in: .whitespaces),
            room: room.trimmingCharacters(in: .whitespaces),
            days: days.sorted(), startTime: Self.clock(start), endTime: Self.clock(end)
        )
        if await model.addWeeklyEvent(draft, term: slot.term) { done() } else { failure = model.problem }
    }

    /// "1–2" for a band of periods, "5" for one.
    private static func label(_ row: AxisRow) -> String {
        guard let periods = row.periods else { return row.startTime }
        return periods[0] == periods[1] ? "\(periods[0])" : "\(periods[0])–\(periods[1])"
    }

    /// `HH:mm` on today's Tokyo date, the way the time pickers hold it.
    private static func time(_ clock: String) -> Date {
        let parts = clock.split(separator: ":").compactMap { Int($0) }
        var day = Calendar.tokyo.dateComponents([.year, .month, .day], from: AppClock.now)
        day.hour = parts.first
        day.minute = parts.last
        return Calendar.tokyo.date(from: day) ?? AppClock.now
    }

    private static func clock(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }
}
