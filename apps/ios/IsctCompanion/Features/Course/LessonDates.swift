import IsctCore
import SwiftUI

/// A rail label as the shells word it: a bare number in the UI language,
/// another series (演習 3) as Core labels it.
func lessonName(_ label: String) -> String {
    !label.isEmpty && label.allSatisfy(\.isASCII) && label.allSatisfy(\.isNumber)
        ? t("lms.lessonNumber", ["number": label]) : label
}

/// A class's day as the lists and messages name it: `2026/10/05 (Mon)`.
private func classDay(_ lesson: ClassLesson) -> String { Format.dayTitle(lesson.date) }

extension ClassLesson {
    /// The day takes place, so it is a lesson.
    var takesPlace: Bool { status == .class || status == .added }
}

/// What a class day's tag says, when it does not simply take place.
private func statusText(_ lesson: ClassLesson) -> String {
    switch lesson.status {
    case .added: t("lessonDates.added")
    case .cancelled: t("lessonDates.cancelled")
    case .closed: lesson.closed ?? t("lessonDates.closed")
    case .class: ""
    }
}

/// The class-day and lesson changes Core offers for one course, each
/// confirmed with Undo (slotledger `3eb157`).
struct LessonEdits {
    let model: AppModel
    let courseId: String
    let content: CourseContent

    /// A lesson change is undone by the marks Core read before it.
    private var undoMarks: WorkspaceIntent { .setLessonMarks(courseId: courseId, marks: content.marks) }

    /// `lesson` is the lesson of the class at `occurrence`.
    func set(_ occurrence: String, _ lesson: LessonContent) async -> Bool {
        guard let sectionId = lesson.sectionId else { return false }
        let name = lessonName(lesson.label)
        let day = content.classes.first { $0.occurrence == occurrence }.map(classDay) ?? ""
        // The shortcut's class says whether it is today's or the next one.
        let text: String
        if occurrence == content.classAt, let at = Format.date(occurrence) {
            text = Calendar.tokyo.isDate(at, inSameDayAs: AppClock.now)
                ? t("app.todaysTimeClassIsRecorded", ["time": Format.time(at), "lesson": name])
                : t("app.yourNextClassDateIs", ["date": "\(day) \(Format.time(at))", "lesson": name])
        } else {
            text = t("lessonDates.classSetTo", ["date": day, "lesson": name])
        }
        return await model.editLessons(
            .recordLesson(courseId: courseId, occurrence: occurrence, sectionId: sectionId), text: text, undo: undoMarks)
    }

    func reset(_ lesson: ClassLesson) async -> Bool {
        await model.editLessons(
            .removeLessonMark(courseId: courseId, occurrence: lesson.occurrence),
            text: t("lessonDates.markRemoved", ["date": classDay(lesson)]), undo: undoMarks)
    }

    /// Saves the class-days draft at once; Undo saves its inverse.
    func saveDays(_ draft: ClassDayDraft) async -> Bool {
        await model.editLessons(
            .editClassDays(courseId: courseId, draft: draft),
            text: t("lessonDates.saved"),
            undo: .editClassDays(courseId: courseId, draft: draft.inverse))
    }
}

private struct ClassWhen: View {
    let lesson: ClassLesson

    var body: some View {
        let off = !lesson.takesPlace
        VStack(alignment: .leading, spacing: Theme.space1) {
            Text(classDay(lesson))
                .font(.body.monospacedDigit().weight(lesson.held || off ? .regular : .medium))
                .foregroundStyle(lesson.held || off ? Theme.muted : Theme.ink)
                .strikethrough(off)
            Text("\(lesson.startTime)–\(lesson.endTime)")
                .font(.footnote.monospacedDigit())
                .foregroundStyle(Theme.muted)
        }
    }
}

extension ClassDayDraft {
    static let empty = ClassDayDraft(cancel: [], hold: [], add: [], remove: [])

    /// Core's `ClassDayDraft::inverse`: what puts back what a draft changed.
    var inverse: ClassDayDraft { ClassDayDraft(cancel: hold, hold: cancel, add: remove, remove: add) }

    var isEmpty: Bool { cancel.isEmpty && hold.isEmpty && add.isEmpty && remove.isEmpty }

    /// The draft once `day` is switched: a day that takes place is cancelled,
    /// any other held; switching it back to how it was saved drops the change.
    func toggled(_ day: ClassLesson, saved: ClassDaysView?) -> ClassDayDraft {
        let cancel = cancel.filter { !day.keys.contains($0) }
        let hold = hold.filter { !day.keys.contains($0) }
        let ranBefore = saved?.classes.first { $0.occurrence == day.occurrence }?.takesPlace ?? true
        let runs = !day.takesPlace
        if runs == ranBefore { return ClassDayDraft(cancel: cancel, hold: hold, add: add, remove: remove) }
        return runs
            ? ClassDayDraft(cancel: cancel, hold: hold + day.keys, add: add, remove: remove)
            : ClassDayDraft(cancel: cancel + day.keys, hold: hold, add: add, remove: remove)
    }

    /// The draft with an added day taken away again.
    func removed(_ day: ClassLesson) -> ClassDayDraft {
        let cancel = cancel.filter { !day.keys.contains($0) }
        let hold = hold.filter { !day.keys.contains($0) }
        return add.contains(day.date)
            ? ClassDayDraft(cancel: cancel, hold: hold, add: add.filter { $0 != day.date }, remove: remove)
            : ClassDayDraft(cancel: cancel, hold: hold, add: add, remove: remove + [day.date])
    }

    func added(_ date: String) -> ClassDayDraft {
        remove.contains(date)
            ? ClassDayDraft(cancel: cancel, hold: hold, add: add, remove: remove.filter { $0 != date })
            : ClassDayDraft(cancel: cancel, hold: hold, add: add + [date], remove: remove)
    }
}

/// The course's class days as chips (slotledger `3eb157`): tap one to cancel
/// it or hold it again, add a day (or Quick add the next one), undo or redo a
/// step, and Save writes it all at once. Core previews the draft, so the
/// lessons follow the days that take place before anything is saved.
struct LessonDatesSheet: View {
    let courseId: String
    let edit: (@escaping (LessonEdits) async -> Bool) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var draft = ClassDayDraft.empty
    @State private var undo: ClassDayDraft?
    @State private var redo: ClassDayDraft?
    @State private var saved: ClassDaysView?
    @State private var view: ClassDaysView?
    @State private var adding = Date()

    private static let civil: DateFormatter = {
        let formatter = DateFormatter()
        formatter.calendar = Calendar.tokyo
        formatter.timeZone = Calendar.tokyo.timeZone
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    private var shown: ClassDaysView? { view ?? saved }

    /// The days a class date can be added on: the course's quarters.
    private var span: ClosedRange<Date>? {
        guard let from = shown?.classFrom.flatMap(Self.civil.date(from:)),
              let to = shown?.classTo.flatMap(Self.civil.date(from:)), from <= to else { return nil }
        return from...to
    }

    private func change(_ next: ClassDayDraft) {
        undo = draft
        redo = nil
        draft = next
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let shown, shown.classes.isEmpty {
                        ContentUnavailableView(t("lessonDates.empty"), systemImage: "calendar")
                    }
                    let savedStatus = Dictionary(
                        (saved?.classes ?? []).map { ($0.occurrence, $0.status) }, uniquingKeysWith: { first, _ in first })
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 88), spacing: Theme.space3)], spacing: Theme.space3) {
                        ForEach(shown?.classes ?? [], id: \.occurrence) { day in
                            ClassDayChip(
                                day: day,
                                edited: savedStatus[day.occurrence] != day.status,
                                toggle: { change(draft.toggled(day, saved: saved)) },
                                remove: { change(draft.removed(day)) })
                        }
                    }
                    .padding(.vertical, Theme.space2)
                } footer: {
                    VStack(alignment: .leading, spacing: Theme.space2) {
                        if let shown, let lessons = shown.lessons, shown.held > lessons {
                            Text(t("lessonDates.tooMany", ["held": shown.held, "lessons": lessons]))
                                .foregroundStyle(Theme.warn)
                        }
                        Text(t("lessonDates.intro"))
                    }
                }
                Section {
                    if let span {
                        DatePicker(t("lessonDates.addDate"), selection: $adding, in: span, displayedComponents: .date)
                            .environment(\.timeZone, Calendar.tokyo.timeZone)
                        let date = Self.civil.string(from: adding)
                        Button(t("lessonDates.addDate"), systemImage: "plus") { change(draft.added(date)) }
                            .disabled(shown?.classes.contains { $0.date == date } ?? true)
                    }
                    if let next = shown?.quickAdd {
                        Button(t("lessonDates.quickAdd", ["date": Format.dayTitle(next)]), systemImage: "calendar.badge.plus") {
                            change(draft.added(next))
                        }
                    }
                }
            }
            .navigationTitle(t("lessonDates.title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel")) { dismiss() }
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    Button(t("common.undo"), systemImage: "arrow.uturn.backward") {
                        guard let undo else { return }
                        redo = draft
                        draft = undo
                        self.undo = nil
                    }
                    .disabled(undo == nil)
                    Button(t("lessonDates.redo"), systemImage: "arrow.uturn.forward") {
                        guard let redo else { return }
                        undo = draft
                        draft = redo
                        self.redo = nil
                    }
                    .disabled(redo == nil)
                    Spacer()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) {
                        let saving = draft
                        edit { await $0.saveDays(saving) }
                        dismiss()
                    }
                    .disabled(draft.isEmpty)
                }
            }
            .task(id: courseId) { saved = await model.classDays(courseId, draft: .empty) }
            // Core previews the draft; the last answer stays on screen meanwhile.
            .task(id: draft) { if let next = await model.classDays(courseId, draft: draft) { view = next } }
            .onAppear { if let span, !span.contains(adding) { adding = span.lowerBound } }
        }
    }
}

/// One class day: the day over its lesson. A cancelled or closed day is
/// struck through; an added day takes the accent and a remove button; an
/// unsaved change takes the ink border.
private struct ClassDayChip: View {
    let day: ClassLesson
    let edited: Bool
    let toggle: () -> Void
    let remove: () -> Void

    var body: some View {
        let off = !day.takesPlace
        HStack(spacing: Theme.space2) {
            Button(action: toggle) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(Format.dayTitle(day.date))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(Theme.muted)
                        .strikethrough(off)
                    Text(day.label.map(lessonName) ?? statusText(day))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(off ? Theme.muted : Theme.ink)
                        .strikethrough(off)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
            .accessibilityHint(t(day.takesPlace ? "lessonDates.markCancelled" : "lessonDates.markHeld"))
            if day.status == .added {
                Button(t("lessonDates.removeDate", ["date": Format.dayTitle(day.date)]), systemImage: "xmark", action: remove)
                    .labelStyle(.iconOnly)
                    .font(.caption)
                    .buttonStyle(.plain)
                    .foregroundStyle(Theme.accent)
            }
        }
        .padding(.horizontal, Theme.space4)
        .padding(.vertical, Theme.space2)
        .background(day.status == .added ? Theme.accentSoft : Theme.surface, in: Capsule())
        .overlay(Capsule().strokeBorder(edited ? Theme.ink : day.status == .added ? Theme.accent : Theme.line))
    }
}

/// Which class a lesson was: the course's classes that take place only, so a
/// day without its class cannot be chosen.
struct ClassDatePickerSheet: View {
    let lesson: LessonContent
    let classes: [ClassLesson]
    let pick: (ClassLesson) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if classes.isEmpty {
                    ContentUnavailableView(t("lessonDates.empty"), systemImage: "calendar")
                }
                ForEach(classes, id: \.occurrence) { item in
                    Button {
                        pick(item)
                        dismiss()
                    } label: {
                        HStack {
                            ClassWhen(lesson: item)
                            Spacer()
                            Text(item.label.map(lessonName) ?? "")
                                .font(.footnote)
                                .foregroundStyle(Theme.muted)
                        }
                    }
                    .foregroundStyle(Theme.ink)
                }
            }
            .navigationTitle(t("lessonDates.pickClass", ["lesson": lessonName(lesson.label)]))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel")) { dismiss() }
                }
            }
        }
    }
}
