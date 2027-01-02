import IsctCore

/// A course's page as of now, read together: what it is, what its lessons
/// hold and the assignments set in them.
struct CoursePage: Sendable {
    let detail: CourseDetail
    let content: CourseContent
    let assignments: [AssignmentDetail]
}

// The class-day and lesson changes Core offers for one course, each confirmed
// with Undo (slotledger `3eb157`).
extension AppModel {
    /// Nil once the course is gone.
    func coursePage(_ id: String) async throws -> CoursePage? {
        guard let content = try await courseContent(id) else { return nil }
        let detail = try await courseDetail(id)
        var assignments: [AssignmentDetail] = []
        for id in detail.assignmentIds {
            if let assignment = try await assignmentDetail(id) { assignments.append(assignment) }
        }
        return CoursePage(detail: detail, content: content, assignments: assignments)
    }

    /// `lesson` is the lesson of the class at `occurrence`. Whether Core took it.
    func recordLesson(_ content: CourseContent, at occurrence: String, as lesson: LessonContent) async -> Bool {
        guard let sectionId = lesson.sectionId else { return false }
        return await change(
            .recordLesson(courseId: content.courseId, occurrence: occurrence, sectionId: sectionId),
            // Undone by the marks Core read before it.
            undoing: UndoAction(
                text: Self.recordedText(content, at: occurrence, as: lesson),
                intent: .setLessonMarks(courseId: content.courseId, marks: content.marks))
        ).value
    }

    /// Saves the class-days draft at once; Undo puts back how it was.
    func saveClassDays(_ courseId: String, _ draft: ClassDayDraft) async throws {
        try await save(
            .editClassDays(courseId: courseId, draft: draft),
            undoing: UndoAction(text: t("lessonDates.saved"), intent: .undoClassDays(courseId: courseId)))
    }

    /// The shortcut's class (`classAt`) says whether it is today's or the next
    /// one; another is named by its date.
    private static func recordedText(_ content: CourseContent, at occurrence: String, as lesson: LessonContent) -> String {
        let day = content.classes.first { $0.occurrence == occurrence }.map { Format.dayTitle($0.date) } ?? ""
        guard occurrence == content.classAt, let at = Format.date(occurrence) else {
            return t("lessonDates.classSetTo", ["date": day, "lesson": lesson.name])
        }
        if content.classAtToday {
            return t("app.todaysTimeClassIsRecorded", ["time": Format.time(at), "lesson": lesson.name])
        }
        return t("app.yourNextClassDateIs", ["date": "\(day) \(Format.time(at))", "lesson": lesson.name])
    }
}
