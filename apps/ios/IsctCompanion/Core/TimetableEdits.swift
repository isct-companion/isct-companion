import Foundation
import IsctCore

/// How saving a timetable form ended.
enum TimetableSave {
    case saved
    /// What it edits was deleted while the form was open.
    case gone
    /// Not saved, with what to tell the person.
    case failed(String)
}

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

    /// A stored weekly event for its form: `.some(nil)` once it is deleted,
    /// none when it could not be read.
    func eventForm(_ id: String) async -> EventForm?? {
        guard case let .eventForm(form)? = await timetableAnswer(.eventForm(eventId: id)) else { return nil }
        return .some(form)
    }

    /// The Monday the timetable opens on and goes back to (Core's
    /// `TimetableHome`).
    func timetableHome(on day: Date) async -> Date? {
        guard case let .timetableHome(monday)? = await timetableAnswer(.timetableHome(date: Self.civil(day)))
        else { return nil }
        return Format.civilDate(monday)
    }

    /// Whether a weekly event's form can be saved, as saving judges it
    /// (Core's `EventCheck`).
    func eventCheck(title: String, days: [UInt8], startTime: String, endTime: String) async -> EventCheck? {
        guard case let .eventCheck(check)? = await timetableAnswer(
            .eventCheck(title: title, days: Data(days), startTime: startTime, endTime: endTime, color: nil))
        else { return nil }
        return check
    }

    /// Adds a weekly event to `termId`, or changes `eventId` by `fields`.
    func saveEvent(termId: String, fields: [String: Any], eventId: String?) async -> TimetableSave {
        let json: String
        do {
            json = String(decoding: try JSONSerialization.data(withJSONObject: fields), as: UTF8.self)
        } catch { return .failed(Self.describe(error)) }
        return await save(.saveEvent(draft: json, termId: termId, eventId: eventId))
    }

    func deleteEvent(_ id: String) async {
        _ = await editWorkspace(.deleteEvent(eventId: id))
    }

    /// Sets the room of one weekly class of a school course for its quarter;
    /// the school's own room, or none, follows the school again.
    func setCourseRoom(_ courseId: String, _ slot: RoomSlot, room: String) async -> TimetableSave {
        await save(.setCourseRoom(courseId: courseId, slot: slot.slot, room: room, base: slot.schoolRoom))
    }

    /// A conflict means only that: these saves go over whatever else changed.
    private func save(_ intent: WorkspaceIntent) async -> TimetableSave {
        do {
            try await commit(intent)
            return .saved
        } catch SdkError.Conflict {
            return .gone
        } catch {
            return .failed(Self.describe(error))
        }
    }

    private func timetableAnswer(_ query: WorkspaceQuery) async -> WorkspaceQueryResult? {
        guard let session,
            case let .schedule(result)? = try? await session.scheduleQuery(queries: [query]).value()
        else { return nil }
        return result.values.first
    }
}
