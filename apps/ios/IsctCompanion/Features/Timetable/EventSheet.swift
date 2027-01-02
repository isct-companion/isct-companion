import IsctCore
import SwiftUI

/// What a weekly event's form opens on: a new event from a long press on an
/// empty cell (that day and its periods), or the stored event a long press on
/// its block names.
struct EventRequest: Identifiable {
    enum Source {
        case new(day: Date, periods: Data?)
        case stored(id: String)
    }

    let id = UUID()
    let source: Source

    static func new(day: Date, periods: Data?) -> Self { Self(source: .new(day: day, periods: periods)) }
    static func stored(_ id: String) -> Self { Self(source: .stored(id: id)) }

    var editsStored: Bool {
        if case .stored = source { return true }
        return false
    }
}

/// A weekly event's form, laid out as the desktop's event editor: title,
/// room, the weekdays it repeats on and its times. Core gives what it opens
/// with (`NewEventDraft` for a new event: the day, the times and the
/// quarter; `EventDraft` for a stored one) and saves it (`saveEvent`); a
/// stored event can also be deleted (`deleteEvent`).
struct EventSheet: View {
    let request: EventRequest
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var term: String?
    @State private var title = ""
    @State private var room = ""
    @State private var days: Set<UInt8> = []
    @State private var start = AppClock.now
    @State private var end = AppClock.now
    /// The stored event and its colour, kept when it is saved again.
    @State private var editing: EditedRow?
    @State private var color: String?
    @State private var ready = false
    @State private var busy = false
    @State private var failure: String?
    @State private var confirmsDelete = false
    /// Core's answer for the form as it is (`EventCheck`); none yet until
    /// it has answered.
    @State private var check: EventCheck?

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    if let failure { ProblemBanner(text: failure) }
                    Section {
                        TextField(t("courses.title"), text: $title)
                        TextField(t("common.room"), text: $room)
                    }
                    Section(t("courses.everyWeekOn")) {
                        WeekdayToggles(days: $days)
                    }
                    Section {
                        DatePicker(t("courses.starts"), selection: $start, displayedComponents: .hourAndMinute)
                        DatePicker(t("courses.ends"), selection: $end, displayedComponents: .hourAndMinute)
                        if ready, check?.problem == .order {
                            Text(t("courses.theEventMustEndAfter")).foregroundStyle(Theme.danger)
                        }
                    } footer: {
                        if let term { Text(term.replacingOccurrences(of: "-", with: " ")) }
                    }
                    // School times are Tokyo times wherever the phone is.
                    .environment(\.timeZone, .tokyo)
                    if editing != nil {
                        Section {
                            Button(t("courses.deleteEvent"), role: .destructive) { confirmsDelete = true }
                        } footer: {
                            Text(t("courses.removeThisEventFromYour"))
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .disabled(!ready || busy)
            .navigationTitle(t(request.editsStored ? "courses.editWeeklyEvent" : "courses.newWeeklyEvent"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("common.cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button(t("common.save")) { Task { await save() } }
                            .disabled(!canSave)
                    }
                }
            }
            .confirmationDialog(
                t("courses.deleteTitle", ["title": title]), isPresented: $confirmsDelete, titleVisibility: .visible
            ) {
                Button(t("common.delete"), role: .destructive) { Task { await delete() } }
            }
        }
        .interactiveDismissDisabled(busy)
        .task { await open() }
        // Core says whether the form can be saved, as saving judges it.
        .task(id: [String(ready), title, Self.clock(start), Self.clock(end)] + days.sorted().map(String.init)) {
            guard ready else { return }
            await attempt {
                check = try await model.eventCheck(
                    title: title, days: days.sorted(), startTime: Self.clock(start), endTime: Self.clock(end))
            }
        }
    }

    private func open() async {
        await attempt {
            switch request.source {
            case let .new(day, periods):
                let draft = try await model.newEventDraft(on: day, periods: periods)
                term = draft.termId
                days = Set(draft.days)
                start = Self.time(draft.startTime) ?? start
                end = Self.time(draft.endTime) ?? end
            case let .stored(id):
                let draft = try await model.eventDraft(id: id)
                editing = draft.editing
                color = draft.color
                term = draft.termId
                title = draft.title
                room = draft.room
                days = Set(draft.days)
                start = Self.time(draft.startTime) ?? start
                end = Self.time(draft.endTime) ?? end
            }
            ready = true
        }
    }

    /// The form keeps what was entered and says why Core did not take it.
    private func attempt(_ work: () async throws -> Void) async {
        failure = nil
        do { try await work() } catch {
            if !Task.isCancelled { failure = AppModel.describe(error) }
        }
    }

    private var trimmedTitle: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var canSave: Bool { ready && term != nil && check != nil && check?.problem == nil }

    private func save() async {
        guard let term, canSave else { return }
        busy = true
        defer { busy = false }
        await attempt {
            try await model.saveEvent(
                termId: term, title: trimmedTitle, room: room.trimmingCharacters(in: .whitespacesAndNewlines),
                days: days.sorted(), startTime: Self.clock(start), endTime: Self.clock(end),
                color: color, editing: editing)
            dismiss()
        }
    }

    private func delete() async {
        guard let editing else { return }
        busy = true
        defer { busy = false }
        await attempt {
            try await model.deleteEvent(editing)
            dismiss()
        }
    }

    /// `13:30` as a time today in Tokyo, for the pickers.
    private static func time(_ clock: String) -> Date? {
        let parts = clock.split(separator: ":").compactMap { Int($0) }
        guard parts.count == 2 else { return nil }
        return Calendar.tokyo.date(bySettingHour: parts[0], minute: parts[1], second: 0, of: AppClock.now)
    }

    /// A picker's time as Core stores it, `HH:mm` in Tokyo.
    private static func clock(_ date: Date) -> String {
        let parts = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }
}

/// Monday to Sunday as capsules; Core's days are 1 = Monday … 7 = Sunday.
private struct WeekdayToggles: View {
    @Binding var days: Set<UInt8>

    var body: some View {
        HStack(spacing: Theme.space2) {
            ForEach(UInt8(1)...UInt8(7), id: \.self) { day in
                let on = days.contains(day)
                Button {
                    if on { days.remove(day) } else { days.insert(day) }
                } label: {
                    Text(Format.weekdays[Int(day) % 7])
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .padding(.vertical, Theme.space4)
                        .frame(maxWidth: .infinity)
                        .foregroundStyle(on ? Theme.accentInk : Theme.ink)
                        .background(on ? Theme.accent : Theme.surface2, in: Capsule())
                }
                .buttonStyle(PressableStyle())
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
    }
}
