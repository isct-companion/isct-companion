import { CalendarDays, Undo2 } from "lucide-react";
import { dayShort } from "../../components/timetable/timetable";
import { EmptyState, Text, UiButton, UiInput } from "../../components/ui";
import type { RoomConflict } from "../../generated/persistence";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { useScheduleQuery, type CourseDetail } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";

/** A room decided in the form, and the school's room it was decided against:
 * none for a class the school no longer lists. Core refuses the save when the
 * school has changed it since. */
export type RoomEdit = {
  room: string;
  base?: string;
  /** Typed back to the room shown: no decision, so not saved. */
  same?: boolean;
};
/** By slot. A slot left out keeps what it has: saving the form for another
 * reason must not settle a conflict. */
export type RoomEdits = Record<string, RoomEdit>;

/** What the school changed after the person set a room (Core's
 * `roomConflicts`). */
export function RoomConflictText({ conflict }: { conflict: RoomConflict }) {
  const slot = `${conflict.term.replace("-", " ")} ${t(dayShort[conflict.day - 1])} ${periodsLabel(conflict.periods)}`;
  return (
    <small className="roomConflict">
      {conflict.schoolRoom === null
        ? t("courses.roomSlotGone", { slot, room: conflict.room })
        : t("courses.roomChangedBySchool", {
            slot,
            room: conflict.room,
            school: conflict.schoolRoom || "—",
          })}
    </small>
  );
}

/** A school course's class times, whose rooms alone the person may set. */
export function SchoolMeetings({
  courseId,
  edits,
  onChange,
}: {
  courseId: string;
  edits: RoomEdits;
  onChange: (edits: RoomEdits) => void;
}) {
  const now = useClock();
  const detail = useScheduleQuery<CourseDetail>({
    kind: "courseDetail",
    courseId,
    now,
  }).value;
  if (!detail) return null;
  const edit = (slot: string, value: RoomEdit) =>
    onChange({ ...edits, [slot]: value });
  /** Whether the person decided this slot against the school's room of now. */
  const decided = (slot: string, school?: string) => {
    const made = edits[slot];
    return Boolean(made && !made.same && made.base === school);
  };
  const gone = detail.roomConflicts.filter(
    ({ slot, schoolRoom }) => schoolRoom === null && !decided(slot),
  );
  return (
    <div className="meetingRows">
      {detail.meetings.map((meeting, index) => {
        const { slot } = meeting;
        const made = slot ? edits[slot] : undefined;
        const room = made?.room ?? meeting.room;
        const school = meeting.schoolRoom ?? meeting.room;
        // The school's change Core reports, or one made while the form was open.
        const conflict =
          slot && !decided(slot, school)
            ? made && made.base !== school
              ? {
                  slot,
                  term: meeting.termIds?.[0] ?? "",
                  day: meeting.days[0],
                  periods: [
                    meeting.periods?.[0] ?? 0,
                    meeting.periods?.at(-1) ?? 0,
                  ] as [number, number],
                  room,
                  schoolRoom: school,
                }
              : detail.roomConflicts.find((item) => item.slot === slot)
            : undefined;
        return (
          <div className="meetingRow schoolTime" key={slot ?? index}>
            <Text size="xs" c="dimmed">
              {meeting.days.map((day) => t(dayShort[day - 1])).join(" / ")}{" "}
              {meeting.startTime}–{meeting.endTime}
              {meeting.termIds?.length
                ? ` · ${meeting.termIds.map((id) => id.replace("-", " ")).join(", ")}`
                : ""}
            </Text>
            <UiInput
              aria-label={t("common.room")}
              placeholder={school || t("common.room")}
              disabled={!slot}
              value={room}
              onChange={(event) =>
                slot &&
                edit(slot, {
                  room: event.target.value,
                  // Typing on is not seeing what the school changed meanwhile.
                  base: made ? made.base : school,
                  same: event.target.value.trim() === meeting.room,
                })
              }
            />
            {slot && !conflict && room !== school && (
              <UiButton
                type="button"
                className="iconButton"
                aria-label={t("courses.useSchoolRoom", { room: school })}
                title={t("courses.useSchoolRoom", { room: school })}
                onClick={() => edit(slot, { room: school, base: school })}
              >
                <Undo2 size={16} aria-hidden />
              </UiButton>
            )}
            {slot && conflict && (
              <div className="roomConflictActions" role="status">
                <RoomConflictText conflict={conflict} />
                <UiButton
                  type="button"
                  className="button small"
                  onClick={() => edit(slot, { room: school, base: school })}
                >
                  {t("exam.usePublished")}
                </UiButton>
                <UiButton
                  type="button"
                  className="textButton"
                  onClick={() => edit(slot, { room, base: school })}
                >
                  {t("exam.keepMine")}
                </UiButton>
              </div>
            )}
          </div>
        );
      })}
      {gone.map((conflict) => (
        <div className="meetingRow schoolTime" key={conflict.slot}>
          <div className="roomConflictActions" role="status">
            <RoomConflictText conflict={conflict} />
            <UiButton
              type="button"
              className="textButton"
              onClick={() => edit(conflict.slot, { room: "" })}
            >
              {t("common.remove")}
            </UiButton>
          </div>
        </div>
      ))}
      {!detail.meetings.length && (
        <EmptyState compact icon={CalendarDays}>
          {t("courses.noSchoolMeetings")}
        </EmptyState>
      )}
    </div>
  );
}
