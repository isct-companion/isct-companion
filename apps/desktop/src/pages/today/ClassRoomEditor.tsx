import { useState } from "react";
import {
  Button,
  Group,
  SegmentedControl,
  Stack,
  TextInput,
} from "@mantine/core";
import { Modal } from "../../components/ui";
import { dayShort, type Block } from "../../components/timetable/timetable";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import type { RoomScope, RoomSlot } from "../../generated/persistence";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { useScheduleQuery } from "../../platform/core-query";
import { workspaceActions } from "../../store/workspace";
import styles from "../../components/forms.module.scss";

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
  const form = useScheduleQuery({
    kind: "classRoom",
    key: block.key,
  }).value;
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
      {form && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            save(room, scope);
          }}
        >
          <Stack aria-busy={busy}>
            {form.conflict && (
              <p role="status">
                {t("courses.roomChangedBySchool", {
                  room: form.conflict.room,
                  school: form.conflict.schoolRoom,
                })}
              </p>
            )}
            {!form.conflict && (
              <>
                <TextInput
                  data-autofocus
                  label={t("common.room")}
                  value={room}
                  description={
                    school && (
                      // The school's room goes into the field.
                      <Button
                        variant="subtle"
                        onClick={() => setEdit({ ...edit, room: school })}
                      >
                        {t("exam.sourceValue", { value: school })}
                      </Button>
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
              </>
            )}
            {error && (
              <p className={styles.formError} role="alert">
                {error}
              </p>
            )}
            <Group justify="flex-end">
              {form.conflict ? (
                <>
                  <Button
                    variant="light"
                    disabled={busy}
                    onClick={() => save(form.room, "slot")}
                  >
                    {t("exam.keepMine")}
                  </Button>
                  <Button disabled={busy} onClick={() => save("", "slot")}>
                    {t("exam.usePublished")}
                  </Button>
                </>
              ) : (
                <>
                  <Button variant="light" disabled={busy} onClick={close}>
                    {t("common.cancel")}
                  </Button>
                  <Button type="submit" disabled={busy}>
                    {t("common.save")}
                  </Button>
                </>
              )}
            </Group>
          </Stack>
        </form>
      )}
    </Modal>
  );
}
