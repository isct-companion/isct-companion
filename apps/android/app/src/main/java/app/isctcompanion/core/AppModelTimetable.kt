package app.isctcompanion.core

import app.isctcompanion.design.Format
import java.time.LocalDate
import org.json.JSONObject

/** How saving a timetable form ended. */
internal sealed interface TimetableSave {
    data object Saved : TimetableSave

    /** What it edits was deleted while the form was open. */
    data object Gone : TimetableSave

    /** Not saved, with what to tell the person. */
    data class Failed(val reason: String) : TimetableSave
}

// What the person changes on the timetable besides a session's mark: their
// weekly events, and the room of a school course's weekly class. A save
// carries only the fields that changed; Core writes those.

/** What a new weekly event starts as (Core's `NewEventDraft`): the weekday
 * and quarter of [day], at [periods]. */
internal suspend fun AppModel.newEventDraft(day: LocalDate, periods: ByteArray): NewEventDraft? =
    (query(WorkspaceQuery.NewEventDraft(Format.civil(day), null, periods)) as? WorkspaceQueryResult.NewEventDraft)?.v1

/** A stored weekly event for its form, whose `v1` is null once it is
 * deleted; null when it could not be read. */
internal suspend fun AppModel.eventForm(id: String): WorkspaceQueryResult.EventForm? =
    query(WorkspaceQuery.EventForm(id)) as? WorkspaceQueryResult.EventForm

/** The Monday the timetable opens on and goes back to (Core's
 * `TimetableHome`). */
internal suspend fun AppModel.timetableHome(day: LocalDate): LocalDate? =
    (query(WorkspaceQuery.TimetableHome(Format.civil(day))) as? WorkspaceQueryResult.TimetableHome)?.let { LocalDate.parse(it.v1) }

/** Whether a weekly event's form can be saved, as saving judges it (Core's
 * `EventCheck`). */
internal suspend fun AppModel.eventCheck(title: String, days: List<Int>, startTime: String, endTime: String): EventCheck? {
    val query = WorkspaceQuery.EventCheck(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, null)
    return (query(query) as? WorkspaceQueryResult.EventCheck)?.v1
}

/** Adds a weekly event to [termId], or changes [eventId] by [fields]. */
internal suspend fun AppModel.saveEvent(termId: String, fields: JSONObject, eventId: String?): TimetableSave =
    save(WorkspaceIntent.SaveEvent(fields.toString(), termId, eventId))

internal suspend fun AppModel.deleteEvent(id: String) {
    commit(WorkspaceIntent.DeleteEvent(id))
}

/** Sets the room of one weekly class of a school course for its quarter; the
 * school's own room, or none, follows the school again. */
internal suspend fun AppModel.setCourseRoom(courseId: String, slot: RoomSlot, room: String): TimetableSave =
    save(WorkspaceIntent.SetCourseRoom(courseId, slot.slot, room, slot.schoolRoom))

/** A conflict means only that: these saves go over whatever else changed. */
private suspend fun AppModel.save(intent: WorkspaceIntent): TimetableSave =
    when (val failure = tryCommit(intent)) {
        null -> TimetableSave.Saved
        is SdkException.Conflict -> TimetableSave.Gone
        else -> TimetableSave.Failed(AppModel.describe(failure))
    }
