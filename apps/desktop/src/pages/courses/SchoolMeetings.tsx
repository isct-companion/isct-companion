import { CalendarDays, Undo2 } from "lucide-react";
import { dayShort } from "../../components/timetable/timetable";
import { EmptyState, Text, UiButton, UiInput } from "../../components/ui";
import type { RoomConflict } from "../../generated/persistence";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { useScheduleQuery, type CourseDetail } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";

/** The rooms decided in the form, by slot. A slot left out keeps what it has:
 * saving the form for another reason must not settle a conflict. */
export type RoomEdits = Record<string, string>;

/** What the school changed after the person set a room (Core's
 * `roomConflicts`). */
export function RoomConflictText({ conflict }: { conflict: RoomConflict }) {
  const slot = `${t(dayShort[conflict.day - 1])} ${periodsLabel(conflict.periods)}`;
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
  const decide = (slot: string, room: string) =>
    onChange({ ...edits, [slot]: room });
  /** Typing back to the room shown is no decision. */
  const type = (slot: string, room: string, shown: string) => {
    if (room !== shown) return decide(slot, room);
    const { [slot]: _, ...rest } = edits;
    onChange(rest);
  };
  const open = detail.roomConflicts.filter(({ slot }) => !(slot in edits));
  const gone = open.filter((conflict) => conflict.schoolRoom === null);
  return (
    <div className="meetingRows">
      {detail.meetings.map((meeting, index) => {
        const { slot } = meeting;
        const room = (slot && edits[slot]) ?? meeting.room;
        const school = meeting.schoolRoom ?? meeting.room;
        const conflict = open.find((item) => item.slot === slot);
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
                slot && type(slot, event.target.value, meeting.room)
              }
            />
            {slot && !conflict && room !== school && (
              <UiButton
                type="button"
                className="iconButton"
                aria-label={t("courses.useSchoolRoom", { room: school })}
                title={t("courses.useSchoolRoom", { room: school })}
                onClick={() => decide(slot, school)}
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
                  onClick={() => decide(slot, school)}
                >
                  {t("exam.usePublished")}
                </UiButton>
                <UiButton
                  type="button"
                  className="textButton"
                  onClick={() => decide(slot, meeting.room)}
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
              onClick={() => decide(conflict.slot, "")}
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
