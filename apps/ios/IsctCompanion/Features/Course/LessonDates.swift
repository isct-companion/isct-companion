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
    var takesPlace: Bool { status == .class || status == .added || status == .quiz }

    /// The type a day has, as a mark: a closed day is a cancelled one.
    var mark: SessionMark {
        switch status {
        case .exam: .exam
        case .quiz: .quiz
        default: takesPlace ? .class : .cancelled
        }
    }
}

/// A class day's types, worded as the timetable's menu words its marks.
private let dayTypes: [(SessionMark, String)] = [
    (.class, "common.markAsClass"), (.exam, "common.markAsExam"),
    (.quiz, "common.markAsQuiz"), (.cancelled, "common.markAsCancelled"),
]

/// What a class day's tag says, when it does not simply take place.
private func statusText(_ lesson: ClassLesson) -> String {
    switch lesson.status {
    case .added: t("lessonDates.added")
    case .quiz: t("lessonDates.quiz")
    case .exam: t("lessonDates.exam")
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

    /// Saves the class-days draft at once; Undo puts back how it was.
    func saveDays(_ draft: ClassDayDraft) async -> Bool {
        await model.editLessons(
            .editClassDays(courseId: courseId, draft: draft),
            text: t("lessonDates.saved"),
            undo: .undoClassDays(courseId: courseId))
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
    static let empty = ClassDayDraft(marks: [], add: [], remove: [])

    var isEmpty: Bool { marks.isEmpty && add.isEmpty && remove.isEmpty }

    /// The draft once `days` take `mark`; a day set back to how it was saved
    /// drops its change.
    func marked(_ days: [ClassLesson], _ mark: SessionMark, saved: ClassDaysView?) -> ClassDayDraft {
        var marks = marks
        for day in days {
            marks.removeAll { day.keys.contains($0.key) }
            let was = saved?.classes.first { $0.occurrence == day.occurrence }?.mark ?? .class
            if mark != was { marks += day.keys.map { DayMark(key: $0, mark: mark) } }
        }
        return ClassDayDraft(marks: marks, add: add, remove: remove)
    }

    /// A tap: a day that takes place is cancelled, any other is a class again.
    func toggled(_ day: ClassLesson, saved: ClassDaysView?) -> ClassDayDraft {
        marked([day], day.takesPlace ? .cancelled : .class, saved: saved)
    }

    /// The draft with an added day taken away again.
    func removed(_ day: ClassLesson) -> ClassDayDraft {
        let marks = marks.filter { !day.keys.contains($0.key) }
        return add.contains(day.date)
            ? ClassDayDraft(marks: marks, add: add.filter { $0 != day.date }, remove: remove)
            : ClassDayDraft(marks: marks, add: add, remove: remove + [day.date])
    }

    func added(_ date: String) -> ClassDayDraft {
        remove.contains(date)
            ? ClassDayDraft(marks: marks, add: add, remove: remove.filter { $0 != date })
            : ClassDayDraft(marks: marks, add: add + [date], remove: remove)
    }
}

/// The course's class days as chips (slotledger `3eb157`): tap one to switch
/// it between class and cancelled, touch and hold for the timetable's type
/// menu, Select to set several, add a day (or Quick add the next one), undo or
/// redo a step, and Save writes it all at once. Core previews the draft, so the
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
    /// Select mode and the days picked in it.
    @State private var selecting = false
    @State private var picked: Set<String> = []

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
                                picked: picked.contains(day.occurrence),
                                tap: {
                                    if selecting {
                                        if picked.remove(day.occurrence) == nil { picked.insert(day.occurrence) }
                                    } else {
                                        change(draft.toggled(day, saved: saved))
                                    }
                                },
                                setType: { mark in change(draft.marked([day], mark, saved: saved)) },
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
                        Text(t("lessonDates.introTouch"))
                    }
                }
                if selecting, !picked.isEmpty {
                    Section(t("lessonDates.picked", ["count": picked.count])) {
                        ForEach(dayTypes, id: \.1) { mark, label in
                            Button(t(label)) {
                                let days = (shown?.classes ?? []).filter { picked.contains($0.occurrence) }
                                change(draft.marked(days, mark, saved: saved))
                                picked = []
                            }
                        }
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
                    Button(t(selecting ? "common.done" : "lessonDates.select")) {
                        selecting.toggle()
                        picked = []
                    }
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

/// One class day: the day over its lesson, in the timetable's terms
/// (`TimetableBlock`): an exam takes the deeper fill and a solid tag, a quiz
/// an outlined tag, a cancelled or closed day is grey, striped and struck
/// through. An added day takes the accent and a remove button; an unsaved
/// change takes the ink border, a picked day the accent.
/// Touch and hold opens the timetable's type menu. The chips share one List
/// row, which takes a `.contextMenu` of any view in it for the whole row (the
/// panel lifted, the first chip's actions run), so each chip is a `Menu`:
/// its own control, the tap its primary action.
private struct ClassDayChip: View {
    let day: ClassLesson
    let edited: Bool
    let picked: Bool
    let tap: () -> Void
    let setType: (SessionMark) -> Void
    let remove: () -> Void

    var body: some View {
        // An exam is held, only not a lesson.
        let off = day.status == .cancelled || day.status == .closed
        let exam = day.status == .exam
        let added = day.status == .added
        let shape = RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous)
        Menu {
            ForEach(dayTypes, id: \.1) { mark, label in
                Button {
                    setType(mark)
                } label: {
                    if day.mark == mark { Label(t(label), systemImage: "checkmark") } else { Text(t(label)) }
                }
            }
        } label: {
            VStack(alignment: .leading, spacing: 0) {
                Text(Format.dayTitle(day.date))
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(Theme.muted)
                    .strikethrough(off)
                HStack(spacing: Theme.space2) {
                    if exam || day.status == .quiz {
                        ExamTag(quiz: !exam, tint: Theme.accent)
                    }
                    if !exam, let text = day.label.map(lessonName) ?? (day.status == .quiz ? nil : statusText(day)) {
                        Text(text)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(off ? Theme.muted : Theme.ink)
                            .strikethrough(off)
                            .lineLimit(1)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            // Room for the remove button laid over the trailing edge.
            .padding(.trailing, added ? Theme.space7 : 0)
            .padding(.horizontal, Theme.space4)
            .padding(.vertical, Theme.space2)
            .background {
                if added || picked {
                    shape.fill(Theme.accentSoft)
                } else if off {
                    shape.fill(Theme.mix(Theme.muted, 0.10, into: Theme.surface))
                        .overlay { Stripes().clipShape(shape) }
                } else if exam {
                    shape.fill(Theme.mix(Theme.accent, Theme.tintExam, into: Theme.surface))
                } else {
                    shape.fill(Theme.surface)
                }
            }
            .overlay(shape.strokeBorder(picked ? Theme.accent : edited ? Theme.ink : added ? Theme.accent : Theme.line))
            .contentShape(.contextMenuPreview, shape)
        } primaryAction: {
            tap()
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .accessibilityHint(t(day.takesPlace ? "lessonDates.markCancelled" : "lessonDates.markHeld"))
        .overlay(alignment: .trailing) {
            if added {
                Button(t("lessonDates.removeDate", ["date": Format.dayTitle(day.date)]), systemImage: "xmark", action: remove)
                    .labelStyle(.iconOnly)
                    .font(.caption)
                    .buttonStyle(.plain)
                    .foregroundStyle(Theme.accent)
                    .padding(.trailing, Theme.space4)
            }
        }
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
