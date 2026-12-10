import IsctCore
import SwiftUI

/// Where a new event starts: the weekday and period band long-pressed on the
/// timetable, or what `+` picks.
struct NewEventSlot: Identifiable {
    let id = UUID()
    let term: String
    /// 1 = Monday … 5 = Friday, as Core numbers weekdays.
    let day: Int
    let startTime: String
    let endTime: String
}

/// New weekly event: the one timetable editor on mobile
/// (`approach/course-editing-desktop-only`). Period chips fill the time from
/// Core's teaching periods; Core checks the event, tidies it and gives it a
/// colour, and the sheet shows why it refused one.
struct WeeklyEventSheet: View {
    let slot: NewEventSlot
    let done: () -> Void
    @Environment(AppModel.self) private var model
    @State private var title = ""
    @State private var room = ""
    @State private var days: Set<Int>
    @State private var start: Date
    @State private var end: Date
    @State private var busy = false
    /// Why Core refused the last save.
    @State private var failure: String?

    init(slot: NewEventSlot, done: @escaping () -> Void) {
        self.slot = slot
        self.done = done
        _days = State(initialValue: [slot.day])
        _start = State(initialValue: Self.time(slot.startTime))
        _end = State(initialValue: Self.time(slot.endTime))
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("courses.title"), text: $title, prompt: Text(t("courses.eventTitleExample")))
                    TextField(t("common.room"), text: $room)
                } header: {
                    Text(Format.term(slot.term))
                }
                .themedRows()
                Section(t("courses.everyWeekOn")) { weekdays }
                    .themedRows()
                Section {
                    if !model.periods.isEmpty { periodChips }
                    DatePicker(t("courses.starts"), selection: $start, displayedComponents: .hourAndMinute)
                    DatePicker(t("courses.ends"), selection: $end, displayedComponents: .hourAndMinute)
                } footer: {
                    if let failure {
                        Text(failure).foregroundStyle(Theme.danger)
                    }
                }
                .themedRows()
            }
            .themedList()
            // A save in flight keeps the sheet and its fields: the result
            // closes it or shows why it failed.
            .disabled(busy)
            .environment(\.timeZone, .tokyo)
            .navigationTitle(t("courses.newWeeklyEvent"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel"), action: done).disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) { Task { await save() } }.disabled(busy)
                }
            }
        }
        .interactiveDismissDisabled(busy)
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
                ForEach(model.periods, id: \.startTime) { period in
                    let on = Self.clock(start) == period.startTime && Self.clock(end) == period.endTime
                    Button {
                        start = Self.time(period.startTime)
                        end = Self.time(period.endTime)
                    } label: {
                        Text(Format.periods(period.periods) ?? period.startTime)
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
        failure = nil
        defer { busy = false }
        let draft = EventDraft(
            title: title, room: room, days: Data(days.map(UInt8.init)),
            startTime: Self.clock(start), endTime: Self.clock(end), color: nil
        )
        if let refused = await model.addWeeklyEvent(draft, term: slot.term) { failure = refused } else { done() }
    }

    /// `HH:mm` on today's Tokyo date, the way the time pickers hold it.
    private static func time(_ clock: String) -> Date {
        let midnight = Calendar.tokyo.startOfDay(for: AppClock.now)
        return midnight.addingTimeInterval(TimeInterval(TimetableAxis.minutes(clock) * 60))
    }

    /// The picker's time as Core's `HH:mm`.
    private static func clock(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }
}
