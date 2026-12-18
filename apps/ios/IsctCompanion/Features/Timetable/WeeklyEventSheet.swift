import IsctCore
import SwiftUI

/// The weekly event a form opens on: a new one at the empty cell pressed (its
/// day and periods), or a stored one.
enum EventRequest: Identifiable {
    case new(day: Date, periods: Data)
    case edit(id: String)

    var id: String {
        switch self {
        case let .new(day, periods): "\(AppModel.civil(day))-\(periods.map(String.init).joined(separator: "-"))"
        case let .edit(id): id
        }
    }
}

/// A weekly event's form, laid out as the desktop's event editor: title,
/// room, the weekdays it repeats on and its times. Core gives what it starts
/// with (`NewEventDraft`, `EventForm`) and saves what changed (`saveEvent`),
/// giving a new event a colour.
struct WeeklyEventSheet: View {
    let request: EventRequest
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    private enum Phase { case loading, unread, gone, ready }
    @State private var phase = Phase.loading
    /// The stored event as the form opened on it; none for a new one.
    @State private var shown: EventForm?
    @State private var term: String?
    @State private var title = ""
    @State private var room = ""
    @State private var days: Set<UInt8> = []
    @State private var start = AppClock.now
    @State private var end = AppClock.now
    @State private var busy = false
    @State private var confirmsDelete = false
    /// Why the last save failed.
    @State private var failure: String?
    /// Core's answer for the form as it is (`EventCheck`); none yet until
    /// it has answered.
    @State private var check: EventCheck?

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    if let failure {
                        Section { Text(failure).foregroundStyle(Theme.danger) }
                    }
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
                        if phase == .ready, check?.problem == .order {
                            Text(t("courses.theEventMustEndAfter")).foregroundStyle(Theme.danger)
                        }
                    } footer: {
                        if let term { Text(term.replacingOccurrences(of: "-", with: " ")) }
                    }
                    // School times are Tokyo times wherever the phone is.
                    .environment(\.timeZone, .tokyo)
                    if eventId != nil {
                        Section {
                            Button(t("common.delete"), role: .destructive) { confirmsDelete = true }
                                .frame(maxWidth: .infinity)
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .disabled(phase != .ready)
            .overlay {
                switch phase {
                case .unread:
                    ContentUnavailableView {
                        Label(t("today.scheduleLoadFailed"), systemImage: "exclamationmark.triangle")
                    } actions: {
                        Button(t("common.retry")) { Task { await load() } }
                    }
                    .background(Theme.bg)
                case .gone:
                    DeletedElsewhere()
                case .loading, .ready:
                    EmptyView()
                }
            }
            .navigationTitle(t(eventId == nil ? "courses.newWeeklyEvent" : "courses.editWeeklyEvent"))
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
        }
        .alert(t("courses.deleteTitle", ["title": shown?.title ?? title]), isPresented: $confirmsDelete) {
            Button(t("common.delete"), role: .destructive) { Task { await delete() } }
            Button(t("common.cancel"), role: .cancel) {}
        }
        .appNoticeFlow()
        .interactiveDismissDisabled(busy)
        .task { await load() }
        // Core says whether the form can be saved, as saving judges it.
        .task(id: [title, Self.clock(start), Self.clock(end)] + days.sorted().map(String.init)) {
            check = await model.eventCheck(
                title: title, days: days.sorted(), startTime: Self.clock(start), endTime: Self.clock(end))
        }
    }

    /// The event edited; none for a new one.
    private var eventId: String? {
        if case let .edit(id) = request { id } else { nil }
    }

    private func load() async {
        switch request {
        case let .new(day, periods):
            guard let draft = await model.newEventDraft(on: day, periods: periods) else { return phase = .unread }
            term = draft.termId
            fill(days: Set(draft.days), from: draft.startTime, to: draft.endTime)
        case let .edit(id):
            guard let answer = await model.eventForm(id) else { return phase = .unread }
            guard let form = answer else { return phase = .gone }
            shown = form
            term = form.termId
            title = form.title
            room = form.room
            fill(days: Set(form.days), from: form.startTime, to: form.endTime)
        }
        phase = .ready
    }

    private var canSave: Bool { phase == .ready && term != nil && check != nil && check?.problem == nil }

    private func fill(days: Set<UInt8>, from: String, to: String) {
        self.days = days
        start = Self.time(from) ?? start
        end = Self.time(to) ?? end
    }

    /// What the form changed, or all of a new event's fields. The days and
    /// times say one thing together, so they go together.
    private var changes: [String: Any] {
        var fields: [String: Any] = [:]
        if title != shown?.title { fields["title"] = title }
        if room != shown?.room { fields["room"] = room }
        let (from, to) = (Self.clock(start), Self.clock(end))
        if days != shown.map({ Set($0.days) }) || from != shown?.startTime || to != shown?.endTime {
            fields["days"] = days.sorted().map(Int.init)
            fields["startTime"] = from
            fields["endTime"] = to
        }
        return fields
    }

    private func save() async {
        guard let term, canSave else { return }
        let changes = changes
        guard !changes.isEmpty else { return dismiss() }
        busy = true
        defer { busy = false }
        switch await model.saveEvent(termId: term, fields: changes, eventId: eventId) {
        case .saved: dismiss()
        case .gone: phase = .gone
        case let .failed(reason): failure = reason
        }
    }

    private func delete() async {
        guard let eventId else { return }
        busy = true
        defer { busy = false }
        await model.deleteEvent(eventId)
        dismiss()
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

/// Covers a form whose subject was deleted while it was open; Cancel leaves.
struct DeletedElsewhere: View {
    var body: some View {
        ContentUnavailableView(t("timetable.deletedElsewhere"), systemImage: "trash")
            .background(Theme.bg)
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
