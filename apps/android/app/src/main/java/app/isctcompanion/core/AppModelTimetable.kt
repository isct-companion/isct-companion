package app.isctcompanion.core

import app.isctcompanion.design.Format
import java.time.LocalDate
import org.json.JSONObject

// What the person changes on the timetable besides a session's mark: their
// weekly events, and the room of a school course's weekly class. A save
// carries only the fields that changed; Core writes those.

/** What a new weekly event starts as (Core's `NewEventDraft`): the weekday
 * and quarter of [day], at [periods]. */
internal suspend fun AppModel.newEventDraft(day: LocalDate, periods: ByteArray): NewEventDraft? =
    (query(WorkspaceQuery.NewEventDraft(Format.civil(day), null, periods)) as? WorkspaceQueryResult.NewEventDraft)?.v1

/** A stored weekly event for its form; none once it is gone. */
internal suspend fun AppModel.eventForm(id: String): EventForm? =
    (query(WorkspaceQuery.EventForm(id)) as? WorkspaceQueryResult.EventForm)?.v1

/** Whether a weekly event's form can be saved, as saving judges it (Core's
 * `EventCheck`). */
internal suspend fun AppModel.eventCheck(title: String, days: List<Int>, startTime: String, endTime: String): EventCheck? {
    val query = WorkspaceQuery.EventCheck(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, null)
    return (query(query) as? WorkspaceQueryResult.EventCheck)?.v1
}

/** Adds a weekly event to [termId], or changes the one [editing] names by
 * [fields]. `false` when Core did not take it. */
internal suspend fun AppModel.saveEvent(termId: String, fields: JSONObject, editing: EditedRow?): Boolean =
    commit(WorkspaceIntent.SaveEvent(fields.toString(), termId, editing))

internal suspend fun AppModel.deleteEvent(id: String) {
    eventForm(id)?.let { commit(WorkspaceIntent.DeleteEvent(it.editing)) }
}

/** Sets the room of one weekly class of a school course for its quarter; the
 * school's own room, or none, follows the school again. */
internal suspend fun AppModel.setCourseRoom(courseId: String, slot: RoomSlot, room: String): Boolean =
    commit(WorkspaceIntent.SetCourseRoom(courseId, slot.slot, room, slot.schoolRoom))
