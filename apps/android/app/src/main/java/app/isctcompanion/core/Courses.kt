package app.isctcompanion.core

import app.isctcompanion.design.Format
import app.isctcompanion.design.classDay
import app.isctcompanion.design.name
import app.isctcompanion.design.t
import app.isctcompanion.shared.screenNow
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred

/** What a course's lessons hold as of now, with the assignments set in them. */
class CourseLessons(val content: CourseContent, val assignments: List<AssignmentDetail>)

/** The courses: their pages and files, and which lesson each class is. */
class Courses internal constructor(private val core: CoreClient, private val assignments: Assignments) {
    /** The quarter's courses as Core lists them for the course list. */
    suspend fun list(term: String): LectureList =
        core.held<WorkspaceQueryResult.LectureList>("lectureList/$term", WorkspaceQuery.LectureList(term, now())).v1

    /** What a course is: its times, rooms, links and exams not over yet. */
    suspend fun detail(id: String): CourseDetail =
        core.held<WorkspaceQueryResult.CourseDetail>("courseDetail/$id", WorkspaceQuery.CourseDetail(id, now())).v1

    /** Null once the course is gone. */
    suspend fun lessons(id: String): CourseLessons? {
        val content = core.held<WorkspaceQueryResult.CourseContent>(
            "courseContent/$id", WorkspaceQuery.CourseContent(id, now()),
        ).v1 ?: return null
        return CourseLessons(content, detail(id).assignmentIds.mapNotNull { assignments.detail(it) })
    }

    /** What a search inside the course finds. Asked fresh each time: an
     * answer held under the course alone would be another query's. */
    suspend fun search(id: String, query: String): CourseSearch =
        core.ask<WorkspaceQueryResult.CourseSearch>(WorkspaceQuery.CourseSearch(id, query)).v1 ?: throw courseGone()

    /** What an item or link of the course opens as; a file is downloaded (or
     * reused) through the signed-in LMS session. */
    suspend fun openMaterial(courseId: String, source: String): Material =
        core.call { it.openMaterial(courseId, source, true, false, null) }

    /** A picture in the course's text, from the course folder or downloaded
     * within Core's automatic download limit. */
    suspend fun loadPicture(courseId: String, source: String): Material =
        core.call { it.loadPicture(courseId, source) }

    // The class-day and lesson changes Core offers for one course, each
    // confirmed with Undo (slotledger `3eb157`).

    /** The class-days editor's preview: the course's class days as [draft]
     * would leave them, numbered, without writing. With [edit], Core makes
     * that change first and the view carries the next draft. */
    suspend fun classDays(courseId: String, draft: ClassDayDraft, edit: ClassDayEdit? = null): ClassDaysView =
        core.ask<WorkspaceQueryResult.ClassDays>(WorkspaceQuery.ClassDays(courseId, now(), draft, edit)).v1
            ?: throw courseGone()

    /** Saves the class-days draft at once; Undo puts back how it was. */
    suspend fun saveClassDays(courseId: String, draft: ClassDayDraft) = core.save(
        WorkspaceIntent.EditClassDays(courseId, draft),
        UndoAction(t("lessonDates.saved"), WorkspaceIntent.UndoClassDays(courseId)),
    )

    /** [lesson] is the lesson of the class at [occurrence]. */
    fun recordLesson(content: CourseContent, occurrence: String, lesson: LessonContent): Deferred<Boolean> {
        val sectionId = lesson.sectionId ?: return CompletableDeferred(false)
        return core.change(
            WorkspaceIntent.RecordLesson(content.courseId, occurrence, sectionId),
            // Undone by the marks Core read before it.
            UndoAction(recordedText(content, occurrence, lesson), WorkspaceIntent.SetLessonMarks(content.courseId, content.marks)),
        )
    }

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

    // Today's 新着 (materials and grades).

    /** Opening an item: Core stops listing it until it changes. */
    fun markRecentSeen(list: RecentKind, id: String) = core.change(WorkspaceIntent.MarkRecentSeen(list, id))

    /** Read all: Core stops listing everything new now, past the few it shows too. */
    fun markAllRecentSeen() = core.change(WorkspaceIntent.MarkAllRecentSeen)

    private fun courseGone() = sdkFailure(ErrorCode.CONFLICT, "The course is no longer there.")

    private fun now() = Format.timestamp(screenNow())
}
