package app.isctcompanion.core

import app.isctcompanion.design.Format
import app.isctcompanion.design.classDay
import app.isctcompanion.design.name
import app.isctcompanion.design.t
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred

/* The class-day and lesson changes Core offers for one course, each confirmed
 * with Undo (slotledger `3eb157`). */

/** A course's page as of now, read together: what it is, what its lessons
 * hold and the assignments set in them. */
internal class CoursePage(val detail: CourseDetail, val content: CourseContent, val assignments: List<AssignmentDetail>)

/** Null once the course is gone. */
internal suspend fun AppModel.coursePage(id: String): CoursePage? {
    val content = courseContent(id) ?: return null
    val detail = courseDetail(id)
    return CoursePage(detail, content, detail.assignmentIds.mapNotNull { assignmentDetail(it) })
}

/** `lesson` is the lesson of the class at `occurrence`. */
internal fun AppModel.recordLesson(content: CourseContent, occurrence: String, lesson: LessonContent): Deferred<Boolean> {
    val sectionId = lesson.sectionId ?: return CompletableDeferred(false)
    return change(
        WorkspaceIntent.RecordLesson(content.courseId, occurrence, sectionId),
        // Undone by the marks Core read before it.
        UndoAction(recordedText(content, occurrence, lesson), WorkspaceIntent.SetLessonMarks(content.courseId, content.marks)),
    )
}

/** Saves the class-days draft at once; Undo puts back how it was. */
internal suspend fun AppModel.saveClassDays(courseId: String, draft: ClassDayDraft) = save(
    WorkspaceIntent.EditClassDays(courseId, draft),
    UndoAction(t("lessonDates.saved"), WorkspaceIntent.UndoClassDays(courseId)),
)

/** The shortcut's class (`classAt`) says whether it is today's or the next
 * one; another is named by its date. */
private fun recordedText(content: CourseContent, occurrence: String, lesson: LessonContent): String {
    val day = content.classes.firstOrNull { it.occurrence == occurrence }?.let(::classDay).orEmpty()
    val at = Format.date(occurrence)
    return when {
        occurrence != content.classAt || at == null -> t("lessonDates.classSetTo", "date" to day, "lesson" to lesson.name)
        content.classAtToday -> t("app.todaysTimeClassIsRecorded", "time" to Format.time(at), "lesson" to lesson.name)
        else -> t("app.yourNextClassDateIs", "date" to "$day ${Format.time(at)}", "lesson" to lesson.name)
    }
}
