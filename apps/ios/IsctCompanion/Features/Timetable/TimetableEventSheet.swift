import IsctCore
import SwiftUI
import UIKit

/// Draft passed into `TimetableEventSheet` when long-pressing an empty slot,
/// tapping the header `+` button, or editing an existing event / manual course.
struct TimetableEventDraft: Identifiable, Equatable {
    enum EntryKind: String, CaseIterable, Identifiable {
        case event
        case course
        var id: String { rawValue }
    }

    enum EventRepeat: String, CaseIterable, Identifiable {
        case weekly
        case oneTime
        var id: String { rawValue }
    }

    enum CourseScheduleMode: String, CaseIterable, Identifiable {
        case weekly
        case dated
        case unscheduled
        var id: String { rawValue }
    }

    let id = UUID()
    var kind: EntryKind
    var existingId: String?
    var termId: String
    var title: String
    var room: String
    /// ISO weekday numbers 1 (Mon) ... 5 (Fri), matching desktop `PersonalEvent.days` and `Meeting.days`.
    var days: Set<Int>
    /// Civil date `YYYY-MM-DD` prefilled from the tapped/long-pressed column.
    var date: String
    var eventRepeat: EventRepeat = .weekly
    var courseScheduleMode: CourseScheduleMode = .weekly
    var datedSessions: [AppModel.DatedCourseSession] = []
    var startTime: String
    var endTime: String
    /// Hex `#rrggbb`, or `nil` to let Core pick a colour automatically.
    var color: String?
}

/// Sheet for adding or editing a personal event (weekly or one-time) or a
/// manual course (weekly, irregular dated sessions, or unscheduled).
struct TimetableEventSheet: View {
    let initial: TimetableEventDraft
    let periodPresets: [(label: String, start: String, end: String)]
    let onDismiss: () -> Void

    @Environment(AppModel.self) private var model
    @State private var kind: TimetableEventDraft.EntryKind
    @State private var eventRepeat: TimetableEventDraft.EventRepeat
    @State private var courseMode: TimetableEventDraft.CourseScheduleMode
    @State private var title: String
    @State private var room: String
    @State private var days: Set<Int>
    @State private var oneTimeDate: Date
    @State private var startDate: Date
    @State private var endDate: Date
    @State private var datedSessions: [EditableSession]
    @State private var selectedHex: String?
    @State private var customColor: Color
    @State private var errorMessage: String?
    @State private var busy = false
    @State private var confirmDelete = false

    private struct EditableSession: Identifiable {
        let id: UUID
        var date: Date
        var startDate: Date
        var endDate: Date
        var room: String
    }

    /// Exact desktop `COURSE_PALETTE` swatches so colors stay identical across PC & iPhone.
    private static let palette: [String] = [
        "#355ba7", "#4f8a8b", "#668879", "#7b8f3a",
        "#b0713f", "#a34e5d", "#806a9d", "#5c7d93",
    ]

    init(
        initial: TimetableEventDraft,
        periodPresets: [(label: String, start: String, end: String)],
        onDismiss: @escaping () -> Void
    ) {
        self.initial = initial
        self.periodPresets = periodPresets
        self.onDismiss = onDismiss
        _kind = State(initialValue: initial.kind)
        _eventRepeat = State(initialValue: initial.eventRepeat)
        _courseMode = State(initialValue: initial.courseScheduleMode)
        _title = State(initialValue: initial.title)
        _room = State(initialValue: initial.room)
        _days = State(initialValue: initial.days)
        let parsedDay = Self.civilDate(from: initial.date)
        _oneTimeDate = State(initialValue: parsedDay)
        _startDate = State(initialValue: Self.timeDate(from: initial.startTime))
        _endDate = State(initialValue: Self.timeDate(from: initial.endTime))
        let sessions: [EditableSession]
        if !initial.datedSessions.isEmpty {
            sessions = initial.datedSessions.map { s in
                EditableSession(
                    id: s.id,
                    date: Self.civilDate(from: s.date),
                    startDate: Self.timeDate(from: s.startTime),
                    endDate: Self.timeDate(from: s.endTime),
                    room: s.room
                )
            }
        } else {
            sessions = [
                EditableSession(
                    id: UUID(),
                    date: parsedDay,
                    startDate: Self.timeDate(from: initial.startTime),
                    endDate: Self.timeDate(from: initial.endTime),
                    room: ""
                )
            ]
        }
        _datedSessions = State(initialValue: sessions)
        _selectedHex = State(initialValue: initial.color)
        _customColor = State(initialValue: Color(hex: initial.color ?? Self.palette[0]))
    }

    private var isEditing: Bool { initial.existingId != nil }
    private var isJa: Bool { Localizer.shared.locale.identifier.hasPrefix("ja") }

    private var sheetTitle: String {
        if isEditing {
            return kind == .event ? t("courses.editWeeklyEvent") : (isJa ? "講義を編集" : "Edit course")
        }
        return t(kind == .event ? "courses.newWeeklyEvent" : "courses.newCourse")
    }

    var body: some View {
        NavigationStack {
            Form {
                if !isEditing {
                    Section {
                        Picker("", selection: $kind) {
                            Text(t("courses.newWeeklyEvent")).tag(TimetableEventDraft.EntryKind.event)
                            Text(t("courses.newCourse")).tag(TimetableEventDraft.EntryKind.course)
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                    }
                }

                Section {
                    TextField(t("courses.title"), text: $title, prompt: Text(kind == .event ? "研究室ゼミ" : (isJa ? "講義名" : "Course title")))
                    TextField(t("common.room"), text: $room)
                } header: {
                    Text(initial.termId.replacingOccurrences(of: "-", with: " "))
                }

                if kind == .event {
                    eventScheduleSections
                } else {
                    courseScheduleSections
                }

                colorSection

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(Theme.danger)
                    }
                }

                if isEditing, let existingId = initial.existingId {
                    Section {
                        Button(role: .destructive) {
                            confirmDelete = true
                        } label: {
                            HStack {
                                Spacer()
                                Text(kind == .event ? t("courses.deleteEvent") : (isJa ? "講義を削除" : "Delete course"))
                                Spacer()
                            }
                        }
                        .disabled(busy)
                        .confirmationDialog(
                            t("courses.deleteTitle", ["title": title.isEmpty ? initial.title : title]),
                            isPresented: $confirmDelete,
                            titleVisibility: .visible
                        ) {
                            Button(t("common.delete"), role: .destructive) {
                                Task { await delete(existingId) }
                            }
                            Button(t("common.cancel"), role: .cancel) {}
                        }
                    }
                }
            }
            .navigationTitle(sheetTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel"), action: onDismiss).disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) {
                        Task { await save() }
                    }
                    .fontWeight(.semibold)
                    .disabled(busy || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    // MARK: - Event Schedule

    @ViewBuilder
    private var eventScheduleSections: some View {
        Section {
            Picker("", selection: $eventRepeat) {
                Text(isJa ? "毎週" : "Weekly").tag(TimetableEventDraft.EventRepeat.weekly)
                Text(isJa ? "1回のみ" : "One-time").tag(TimetableEventDraft.EventRepeat.oneTime)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            if eventRepeat == .weekly {
                weekdayChips
            } else {
                DatePicker(isJa ? "日付" : "Date", selection: $oneTimeDate, displayedComponents: .date)
            }
        } header: {
            Text(eventRepeat == .weekly ? t("courses.everyWeekOn") : (isJa ? "日程" : "Schedule"))
        }

        timeSection(start: $startDate, end: $endDate)
    }

    // MARK: - Course Schedule

    @ViewBuilder
    private var courseScheduleSections: some View {
        Section {
            Picker("", selection: $courseMode) {
                Text(isJa ? "毎週" : "Weekly").tag(TimetableEventDraft.CourseScheduleMode.weekly)
                Text(isJa ? "日付指定" : "Specific dates").tag(TimetableEventDraft.CourseScheduleMode.dated)
                Text(isJa ? "時間未定" : "Unscheduled").tag(TimetableEventDraft.CourseScheduleMode.unscheduled)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            if courseMode == .weekly {
                weekdayChips
            } else if courseMode == .unscheduled {
                Text(isJa
                    ? "固定の曜日・時限がない講義（オンデマンド・不定期など）として講義一覧に追加されます。"
                    : "Added to this quarter's course list without occupying a fixed weekly timetable slot.")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
            }
        } header: {
            Text(isJa ? "開講スケジュール" : "Schedule")
        }

        if courseMode == .weekly {
            timeSection(start: $startDate, end: $endDate)
        } else if courseMode == .dated {
            ForEach($datedSessions) { $session in
                Section {
                    DatePicker(isJa ? "日付" : "Date", selection: $session.date, displayedComponents: .date)
                    DatePicker(t("courses.starts"), selection: $session.startDate, displayedComponents: .hourAndMinute)
                    DatePicker(t("courses.ends"), selection: $session.endDate, displayedComponents: .hourAndMinute)
                    TextField(t("common.room"), text: $session.room, prompt: Text(room.isEmpty ? t("common.room") : room))
                    if datedSessions.count > 1 {
                        Button(role: .destructive) {
                            datedSessions.removeAll { $0.id == session.id }
                        } label: {
                            Label(isJa ? "この日程を削除" : "Remove date", systemImage: "minus.circle")
                                .font(.footnote)
                        }
                    }
                }
            }
            Section {
                Button {
                    let last = datedSessions.last
                    let nextDate = Calendar.tokyo.date(byAdding: .day, value: 7, to: last?.date ?? oneTimeDate) ?? oneTimeDate
                    datedSessions.append(EditableSession(
                        id: UUID(),
                        date: nextDate,
                        startDate: last?.startDate ?? startDate,
                        endDate: last?.endDate ?? endDate,
                        room: ""
                    ))
                } label: {
                    Label(isJa ? "日程を追加" : "Add another date", systemImage: "plus.circle.fill")
                }
            }
        }
    }

    // MARK: - Shared Controls

    private var weekdayChips: some View {
        HStack(spacing: Theme.space2) {
            ForEach(1...5, id: \.self) { day in
                let on = days.contains(day)
                Button {
                    if on { days.remove(day) } else { days.insert(day) }
                } label: {
                    Text(Format.weekdays[day % 7])
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, Theme.space3)
                        .foregroundStyle(on ? Theme.accentInk : Theme.ink)
                        .background(on ? Theme.accent : Theme.surface2, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.vertical, Theme.space1)
    }

    private func timeSection(start: Binding<Date>, end: Binding<Date>) -> some View {
        Section {
            if !periodPresets.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: Theme.space2) {
                        ForEach(periodPresets, id: \.label) { preset in
                            let active = Self.hhmm(start.wrappedValue) == preset.start && Self.hhmm(end.wrappedValue) == preset.end
                            Button {
                                start.wrappedValue = Self.timeDate(from: preset.start)
                                end.wrappedValue = Self.timeDate(from: preset.end)
                            } label: {
                                Text(preset.label)
                                    .font(.caption.weight(.semibold).monospacedDigit())
                                    .padding(.horizontal, Theme.space4)
                                    .padding(.vertical, Theme.space2)
                                    .foregroundStyle(active ? Theme.accentInk : Theme.ink)
                                    .background(active ? Theme.accent : Theme.surface2, in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            DatePicker(t("courses.starts"), selection: start, displayedComponents: .hourAndMinute)
            DatePicker(t("courses.ends"), selection: end, displayedComponents: .hourAndMinute)
        }
    }

    private var colorSection: some View {
        Section(t("courses.color")) {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Theme.space3), count: 5), spacing: Theme.space3) {
                ForEach(Self.palette, id: \.self) { hex in
                    let on = selectedHex?.lowercased() == hex
                    Button {
                        selectedHex = on ? nil : hex
                        if !on { customColor = Color(hex: hex) }
                    } label: {
                        Circle()
                            .fill(Color(hex: hex))
                            .frame(width: 30, height: 30)
                            .overlay {
                                if on {
                                    Image(systemName: "checkmark")
                                        .font(.caption.bold())
                                        .foregroundStyle(.white)
                                }
                            }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(hex)
                }
                ColorPicker("", selection: $customColor, supportsOpacity: false)
                    .labelsHidden()
                    .frame(width: 30, height: 30)
                    .accessibilityLabel(t("courses.customColor"))
                    .onChange(of: customColor) { _, next in
                        selectedHex = Self.hex(from: next)
                    }
            }
            .padding(.vertical, Theme.space1)
        }
    }

    // MARK: - Actions

    private func save() async {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        errorMessage = nil

        let submit: () async -> String?
        switch kind {
        case .event:
            let start = Self.hhmm(startDate)
            let end = Self.hhmm(endDate)
            guard start < end else {
                errorMessage = t("courses.theEventMustEndAfter")
                return
            }
            let eventDate: String?
            let sortedDays: [Int]
            if eventRepeat == .oneTime {
                eventDate = AppModel.civil(oneTimeDate)
                sortedDays = []
            } else {
                guard !days.isEmpty else {
                    errorMessage = t("courses.pickAtLeastOneWeekday")
                    return
                }
                eventDate = nil
                sortedDays = days.sorted()
            }
            submit = {
                await model.saveWeeklyEvent(
                    title: trimmed, room: room, days: sortedDays, date: eventDate,
                    startTime: start, endTime: end, color: selectedHex,
                    termId: initial.termId, existingId: initial.existingId
                )
            }

        case .course:
            let schedule: AppModel.CourseScheduleInput
            switch courseMode {
            case .weekly:
                guard !days.isEmpty else {
                    errorMessage = t("courses.pickAtLeastOneWeekday")
                    return
                }
                let start = Self.hhmm(startDate)
                let end = Self.hhmm(endDate)
                guard start < end else {
                    errorMessage = t("courses.theEventMustEndAfter")
                    return
                }
                schedule = .weekly(days: days.sorted(), startTime: start, endTime: end)
            case .dated:
                var built: [AppModel.DatedCourseSession] = []
                for s in datedSessions {
                    let st = Self.hhmm(s.startDate)
                    let et = Self.hhmm(s.endDate)
                    guard st < et else {
                        errorMessage = t("courses.theEventMustEndAfter")
                        return
                    }
                    built.append(AppModel.DatedCourseSession(
                        id: s.id, date: AppModel.civil(s.date),
                        startTime: st, endTime: et, room: s.room
                    ))
                }
                guard !built.isEmpty else { return }
                schedule = .dated(sessions: built)
            case .unscheduled:
                schedule = .unscheduled
            }
            submit = {
                await model.saveManualCourse(
                    title: trimmed, room: room, schedule: schedule,
                    color: selectedHex, termId: initial.termId, existingId: initial.existingId
                )
            }
        }

        busy = true
        defer { busy = false }
        if let err = await submit() {
            errorMessage = err
        } else {
            onDismiss()
        }
    }

    private func delete(_ id: String) async {
        errorMessage = nil
        busy = true
        defer { busy = false }
        let err: String? = kind == .event
            ? await model.deleteWeeklyEvent(id)
            : await model.deleteManualCourse(id)
        if let err {
            errorMessage = err
        } else {
            onDismiss()
        }
    }

    private static func civilDate(from yyyyMMdd: String) -> Date {
        AppModel.date(yyyyMMdd + "T00:00:00+09:00") ?? AppClock.now
    }

    private static func timeDate(from hhmm: String) -> Date {
        let parts = hhmm.split(separator: ":").compactMap { Int($0) }
        var comps = Calendar.tokyo.dateComponents([.year, .month, .day], from: AppClock.now)
        comps.hour = parts.count > 0 ? parts[0] : 13
        comps.minute = parts.count > 1 ? parts[1] : 30
        return Calendar.tokyo.date(from: comps) ?? AppClock.now
    }

    private static func hhmm(_ date: Date) -> String {
        let comps = Calendar.tokyo.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", comps.hour ?? 0, comps.minute ?? 0)
    }

    private static func hex(from color: Color) -> String? {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        guard UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a) else { return nil }
        return String(format: "#%02x%02x%02x", Int(round(r * 255)), Int(round(g * 255)), Int(round(b * 255)))
    }
}
