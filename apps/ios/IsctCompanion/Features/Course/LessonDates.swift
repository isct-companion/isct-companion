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

private func sourceText(_ source: LessonSource?) -> String {
    switch source {
    case .marked: t("lessonDates.sourceMarked")
    case .plan: t("lessonDates.sourcePlan")
    case .counted: t("lessonDates.sourceCounted")
    case nil: ""
    }
}

/// The lesson changes Core offers for one course, each confirmed with Undo,
/// which puts back the marks Core read before it (`CourseContent.marks`).
struct LessonEdits {
    let model: AppModel
    let courseId: String
    let content: CourseContent

    private var undo: WorkspaceIntent { .setLessonMarks(courseId: courseId, marks: content.marks) }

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
            .recordLesson(courseId: courseId, occurrence: occurrence, sectionId: sectionId), text: text, undo: undo)
    }

    func reset(_ lesson: ClassLesson) async -> Bool {
        await model.editLessons(
            .removeLessonMark(courseId: courseId, occurrence: lesson.occurrence),
            text: t("lessonDates.markRemoved", ["date": classDay(lesson)]), undo: undo)
    }

    func clear() async -> Bool {
        await model.editLessons(
            .setLessonMarks(courseId: courseId, marks: []), text: t("lessonDates.marksCleared"), undo: undo)
    }
}

private struct ClassWhen: View {
    let lesson: ClassLesson

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space1) {
            Text(classDay(lesson))
                .font(.body.monospacedDigit().weight(lesson.held ? .regular : .medium))
                .foregroundStyle(lesson.held ? Theme.muted : Theme.ink)
            Text("\(lesson.startTime)–\(lesson.endTime)")
                .font(.footnote.monospacedDigit())
                .foregroundStyle(Theme.muted)
        }
    }
}

/// The course's classes over its quarters with the lesson each is, every one
/// editable: Core matches them from the calendar and the course's schedule,
/// and a lesson set here carries on to the classes after it.
struct LessonDatesSheet: View {
    let content: CourseContent
    let lessons: [LessonContent]
    let edit: (@escaping (LessonEdits) async -> Bool) -> Void
    @Environment(\.dismiss) private var dismiss

    private var rail: [LessonContent] { lessons.filter { $0.number != nil && $0.sectionId != nil } }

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
                if !content.marks.isEmpty {
                    Section {
                        Button(t("lessonDates.resetAll")) { edit { await $0.clear() } }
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
        }
    }

    private func row(_ lesson: ClassLesson) -> some View {
        HStack(spacing: Theme.space4) {
            ClassWhen(lesson: lesson)
            Spacer()
            VStack(alignment: .trailing, spacing: Theme.space1) {
                Menu {
                    ForEach(rail, id: \.section) { option in
                        Button(lessonName(option.label)) { edit { await $0.set(lesson.occurrence, option) } }
                    }
                } label: {
                    Label(lesson.label.map(lessonName) ?? t("lessonDates.noLesson"), systemImage: "chevron.up.chevron.down")
                        .labelStyle(.titleAndIcon)
                }
                HStack(spacing: Theme.space3) {
                    Text(sourceText(lesson.source))
                        .font(.footnote)
                        .foregroundStyle(Theme.muted)
                    if lesson.source == .marked {
                        Button(t("lessonDates.reset")) { edit { await $0.reset(lesson) } }
                            .font(.footnote)
                            .buttonStyle(.borderless)
                    }
                }
            }
        }
    }
}

/// Which class a lesson was: the course's class dates only, so a day without
/// its class cannot be chosen.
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
