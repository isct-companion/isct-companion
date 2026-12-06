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

    /// A class day that takes place is cancelled; any other is held.
    func toggle(_ lesson: ClassLesson) async -> Bool {
        let cancel = lesson.takesPlace
        return await model.editLessons(
            .setClassCancelled(keys: lesson.keys, cancelled: cancel),
            text: t(cancel ? "lessonDates.cancelledOn" : "lessonDates.heldOn", ["date": classDay(lesson)]),
            undo: .setClassCancelled(keys: lesson.keys, cancelled: !cancel))
    }

    func add(_ date: String) async -> Bool {
        await model.editLessons(
            .addClassDate(courseId: courseId, date: date),
            text: t("lessonDates.addedOn", ["date": Format.dayTitle(date)]),
            undo: .removeClassDate(courseId: courseId, date: date))
    }

    func remove(_ date: String) async -> Bool {
        await model.editLessons(
            .removeClassDate(courseId: courseId, date: date),
            text: t("lessonDates.removedOn", ["date": Format.dayTitle(date)]),
            undo: .addClassDate(courseId: courseId, date: date))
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

/// The course's class days over its quarters (slotledger `3eb157`): tap one
/// to cancel it or hold it again, add a day the course meets, and the lessons
/// follow the classes that take place.
struct LessonDatesSheet: View {
    let content: CourseContent
    let edit: (@escaping (LessonEdits) async -> Bool) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var adding = Date()

    private static let civil: DateFormatter = {
        let formatter = DateFormatter()
        formatter.calendar = Calendar.tokyo
        formatter.timeZone = Calendar.tokyo.timeZone
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    /// The days a class date can be added on: the course's quarters.
    private var span: ClosedRange<Date>? {
        guard let from = content.classFrom.flatMap(Self.civil.date(from:)),
              let to = content.classTo.flatMap(Self.civil.date(from:)), from <= to else { return nil }
        return from...to
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if content.classes.isEmpty {
                        ContentUnavailableView(t("lessonDates.empty"), systemImage: "calendar")
                    }
                    ForEach(content.classes, id: \.occurrence) { lesson in
                        row(lesson)
                    }
                } footer: {
                    Text(t("lessonDates.intro"))
                }
                if let span {
                    Section {
                        DatePicker(t("lessonDates.addDate"), selection: $adding, in: span, displayedComponents: .date)
                            .environment(\.timeZone, Calendar.tokyo.timeZone)
                        let date = Self.civil.string(from: adding)
                        Button(t("lessonDates.addDate"), systemImage: "plus") { edit { await $0.add(date) } }
                            .disabled(content.classes.contains { $0.date == date })
                    }
                }
            }
            .navigationTitle(t("lessonDates.title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.done")) { dismiss() }
                }
            }
            .onAppear { if let span, !span.contains(adding) { adding = span.lowerBound } }
        }
    }

    private func row(_ lesson: ClassLesson) -> some View {
        HStack(spacing: Theme.space4) {
            Button {
                edit { await $0.toggle(lesson) }
            } label: {
                HStack(spacing: Theme.space4) {
                    ClassWhen(lesson: lesson)
                    Spacer()
                    VStack(alignment: .trailing, spacing: Theme.space1) {
                        if let label = lesson.label {
                            Text(lessonName(label)).font(.subheadline.weight(.semibold))
                        }
                        let tag = statusText(lesson)
                        if !tag.isEmpty {
                            Text(tag).font(.footnote).foregroundStyle(Theme.muted)
                        }
                    }
                }
                .contentShape(Rectangle())
            }
            .foregroundStyle(Theme.ink)
            .accessibilityHint(t(lesson.takesPlace ? "lessonDates.markCancelled" : "lessonDates.markHeld"))
            if lesson.status == .added {
                Button(t("lessonDates.removeDate", ["date": classDay(lesson)]), systemImage: "xmark") {
                    edit { await $0.remove(lesson.date) }
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
            } else if lesson.source == .marked {
                Button(t("lessonDates.reset")) { edit { await $0.reset(lesson) } }
                    .font(.footnote)
                    .buttonStyle(.borderless)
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
