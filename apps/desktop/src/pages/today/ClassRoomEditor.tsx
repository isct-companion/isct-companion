import { useState } from "react";
import {
  Button,
  Group,
  Modal,
  SegmentedControl,
  Stack,
  TextInput,
} from "../../components/ui";
import { ConflictChoice } from "../../components/ConflictChoice";
import { dayShort, type Block } from "../../components/timetable/timetable";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import type {
  ClassRoom,
  RoomScope,
  RoomSlot,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { useScheduleQuery } from "../../platform/core-query";
import { workspaceActions } from "../../store/workspace";

/** `每周五 第 7–8 节`, or its own times for a class without periods. */
const slotLabel = (slot: RoomSlot) =>
  t("timetable.everyWeekAt", {
    day: t(dayShort[slot.day - 1]),
    time: periodsLabel(slot.periods) ?? `${slot.startTime}–${slot.endTime}`,
  });

const scopeLabel = (scope: RoomScope, slot: RoomSlot | null) =>
  scope === "course"
    ? t("timetable.everyClass")
    : scope === "slot" && slot
      ? slotLabel(slot)
      : t("timetable.thisLessonOnly");

/** The room of one class, for the classes Core's `ClassRoom` offers. An empty
 * room follows the school, or the weekly room. */
export function ClassRoomEditor({
  block,
  close,
}: {
  block: Block;
  close: () => void;
}) {
  const { busy, error, run } = useSubmissionGuard();
  const live = useScheduleQuery<ClassRoom>({
    kind: "classRoom",
    key: block.key,
  });
  // The form as it opened: `seen` is the room the person saw, also when the
  // school changes it while they type.
  const [form, setForm] = useState<ClassRoom>();
  if (!form && live.value && !live.pending) setForm(live.value);
  // What the person changed; the rest stays as the form opened.
  const [edit, setEdit] = useState<{ room?: string; scope?: RoomScope }>({});
  const room = edit.room ?? form?.room ?? "";
  const scope = edit.scope ?? form?.scope ?? "once";
  const save = (room: string, scope: RoomScope) =>
    void run(async () => {
      await workspaceActions.mutate({
        kind: "setClassRoom",
        key: block.key,
        room,
        scope,
        seen: form?.seen,
      });
      close();
    });
  const school = form?.schoolRoom;
  return (
    <Modal
      opened
      onClose={() => !busy && close()}
      closeOnClickOutside={!busy}
      closeOnEscape={!busy}
      title={`${t("timetable.changeRoom")} · ${block.title}`}
      size="sm"
    >
      {form?.conflict && (
        <ConflictChoice
          label={t("common.room")}
          mine={form.conflict.room}
          published={form.conflict.schoolRoom}
          busy={busy}
          onKeep={() => save(form.room, "slot")}
          onFollow={() => save("", "slot")}
        />
      )}
      {form && !form.conflict && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            save(room, scope);
          }}
        >
          <Stack aria-busy={busy}>
            <TextInput
              autoFocus
              label={t("common.room")}
              value={room}
              description={
                school && (
                  // The school's room goes into the field.
                  <button
                    type="button"
                    className="textButton"
                    onClick={() => setEdit({ ...edit, room: school })}
                  >
                    {t("exam.sourceValue", { value: school })}
                  </button>
                )
              }
              onChange={(event) =>
                setEdit({ ...edit, room: event.currentTarget.value })
              }
            />
            {form.scopes.length > 1 && (
              <SegmentedControl
                aria-label={t("timetable.changeRoom")}
                value={scope}
                onChange={(value) =>
                  setEdit({ ...edit, scope: value as RoomScope })
                }
                data={form.scopes.map((value) => ({
                  value,
                  label: scopeLabel(value, form.slot),
                }))}
              />
            )}
            <Group justify="flex-end">
              <Button variant="default" disabled={busy} onClick={close}>
                {t("common.cancel")}
              </Button>
              <Button type="submit" disabled={busy}>
                {t("common.save")}
              </Button>
            </Group>
          </Stack>
        </form>
      )}
      {error && (
        <p className="formError" role="alert">
          {error}
        </p>
      )}
    </Modal>
  );
}
