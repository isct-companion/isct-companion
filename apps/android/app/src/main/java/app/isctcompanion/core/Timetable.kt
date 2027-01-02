package app.isctcompanion.core

import app.isctcompanion.design.Format
import app.isctcompanion.design.t
import app.isctcompanion.shared.screenNow
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.temporal.TemporalAdjusters
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** The timetable: its weeks, the marks on single classes, their rooms and the
 * weekly events. */
class Timetable internal constructor(
    private val core: CoreClient,
    private val scope: CoroutineScope,
    private val today: () -> TodayView?,
) {
    internal val weeks = TimetableWeeks()
    private val sessionMarks = Mutex()

    /** The last axis Core gave, so a timetable draws its rows at once. */
    var lastAxis: TimetableAxis? = null
        private set

    /** The Monday the timetable opens on (Core's `TodayView.timetableMonday`):
     * this week's, or the coming week's on a weekend day this week does not
     * show; this week's until Core has answered. */
    val openingMonday: LocalDate
        get() = today()?.timetableMonday?.let(LocalDate::parse)
            ?: Format.today().with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))

    /** Reads the week of [monday] into [weeks]. */
    suspend fun readWeek(monday: LocalDate) {
        val page = core.call { session ->
            weeks.week(monday, session) { session.scheduleQuery(listOf(it)) }
        }
        // Null when a newer read took this one's place.
        if (page != null) lastAxis = page.axis
    }

    /** Every week of the academic year (April–March) [date] belongs to. */
    suspend fun yearOf(date: LocalDate): TimetableYear =
        year(core.ask<WorkspaceQueryResult.AcademicYears>(WorkspaceQuery.AcademicYears(Format.civil(date), 0)).v1.currentYear)

    /** Every week of an academic year with its quarter, for the week picker. */
    suspend fun year(year: Int): TimetableYear =
        core.held<WorkspaceQueryResult.TimetableYear>("timetableYear/$year", WorkspaceQuery.TimetableYear(year)).v1

    /** A quarter as an iCalendar file, written by Core as the desktop's export. */
    suspend fun quarterIcs(term: String, scope: CalendarExportScope): String =
        core.ask<WorkspaceQueryResult.QuarterIcs>(WorkspaceQuery.QuarterIcs(term, scope, Format.timestamp(screenNow()))).v1

    /** Marks one session (`Occurrence.key`); `CLASS` is a plain class, and
     * Core clears the mark when that is the default. Marks commit one at a
     * time, in the order they were tapped; Undo puts back the record exactly
     * as Core found it. */
    fun markSession(key: String, mark: SessionMark): Deferred<Boolean> = scope.async {
        sessionMarks.withLock {
            core.change(
                WorkspaceIntent.MarkSession(key, mark),
                UndoAction(t(markedText(mark)), WorkspaceIntent.UndoMarkSession(key)),
            ).await()
        }
    }

    private fun markedText(mark: SessionMark) = when (mark) {
        SessionMark.EXAM -> "app.markedExam"
        SessionMark.QUIZ -> "app.markedQuiz"
        SessionMark.CANCELLED -> "app.markedCancelled"
        SessionMark.CLASS -> "app.markedClass"
    }

    /** The form for a class's room, where `Occurrence.roomEditable` offers it. */
    suspend fun classRoom(key: String): ClassRoom =
        core.ask<WorkspaceQueryResult.ClassRoom>(WorkspaceQuery.ClassRoom(key)).v1

    /** Sets it for the classes [scope] names. */
    suspend fun setClassRoom(key: String, room: String, scope: RoomScope) =
        core.save(WorkspaceIntent.SetClassRoom(key, room, scope, null))

    /** Whether a weekly event's form can be saved, as saving judges it
     * (Core's `EventCheck`). */
    suspend fun eventCheck(title: String, days: List<Int>, startTime: String, endTime: String): EventCheck =
        core.ask<WorkspaceQueryResult.EventCheck>(WorkspaceQuery.EventCheck(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, null)).v1

    /** What a new weekly event starts as (Core's `NewEventDraft`): the
     * weekday and quarter of [day], at [periods]. */
    suspend fun newEventDraft(day: LocalDate, periods: ByteArray): NewEventDraft =
        core.ask<WorkspaceQueryResult.NewEventDraft>(WorkspaceQuery.NewEventDraft(Format.civil(day), null, periods)).v1

    /** A stored weekly event as its form opens on it (Core's `EventDraft`). */
    suspend fun eventDraft(id: String): EventDraft =
        core.ask<WorkspaceQueryResult.EventDraft>(WorkspaceQuery.EventDraft(id)).v1

    /** Saves a weekly event to [termId] (`WorkspaceIntent.SaveEvent`), as the
     * desktop's event editor does: a new one, to which Core gives a colour,
     * or with [editing] the stored one its form opened on, keeping [color]. */
    suspend fun saveEvent(
        termId: String, title: String, room: String, days: List<Int>, startTime: String, endTime: String,
        color: String?, editing: EditedRow?,
    ) {
        val draft = EventFields(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, room, color)
        core.save(WorkspaceIntent.SaveEvent(draft, termId, editing))
    }

    /** Deletes the stored weekly event its form opened on. */
    suspend fun deleteEvent(editing: EditedRow) = core.save(WorkspaceIntent.DeleteEvent(editing))

    internal fun clear() {
        weeks.invalidate(discard = true)
        lastAxis = null
    }
}
