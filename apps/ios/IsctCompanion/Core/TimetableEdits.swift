import Foundation
import IsctCore

/// What the person changes on the timetable besides a session's mark: their
/// weekly events, and the room of a school course's weekly class. A save
/// carries only the fields that changed; Core writes those.
extension AppModel {
    /// What a new weekly event starts as (Core's `NewEventDraft`): the
    /// weekday and quarter of `day`, at `periods`.
    func newEventDraft(on day: Date, periods: Data) async -> NewEventDraft? {
        guard case let .newEventDraft(draft)? = await timetableAnswer(
            .newEventDraft(date: Self.civil(day), weekday: nil, periods: periods))
        else { return nil }
        return draft
    }

    /// A stored weekly event for its form; none once it is gone.
    func eventForm(_ id: String) async -> EventForm? {
        guard case let .eventForm(form)? = await timetableAnswer(.eventForm(eventId: id)) else { return nil }
        return form
    }

    /// Whether a weekly event's form can be saved, as saving judges it
    /// (Core's `EventCheck`).
    func eventCheck(title: String, days: [UInt8], startTime: String, endTime: String) async -> EventCheck? {
        guard case let .eventCheck(check)? = await timetableAnswer(
            .eventCheck(title: title, days: Data(days), startTime: startTime, endTime: endTime, color: nil))
        else { return nil }
        return check
    }

    /// Adds a weekly event to `termId`, or changes the one `editing` names by
    /// `fields`. `false` when Core did not take it.
    func saveEvent(termId: String, fields: [String: Any], editing: EditedRow?) async -> Bool {
        guard let data = try? JSONSerialization.data(withJSONObject: fields),
            let json = String(data: data, encoding: .utf8)
        else { return false }
        return await editWorkspace(.saveEvent(draft: json, termId: termId, editing: editing))
    }

    func deleteEvent(_ id: String) async {
        guard let form = await eventForm(id) else { return }
        _ = await editWorkspace(.deleteEvent(event: form.editing))
    }

    /// Sets the room of one weekly class of a school course for its quarter;
    /// the school's own room, or none, follows the school again.
    func setCourseRoom(_ courseId: String, _ slot: RoomSlot, room: String) async -> Bool {
        await editWorkspace(.setCourseRoom(courseId: courseId, slot: slot.slot, room: room, base: slot.schoolRoom))
    }

    private func timetableAnswer(_ query: WorkspaceQuery) async -> WorkspaceQueryResult? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [query]).value()
        else { return nil }
        return result.values.first
    }
}
