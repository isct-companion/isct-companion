import {
  Anchor,
  Button,
  SegmentedControl,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { useForm } from "@mantine/form";
import { FormActions, Modal } from "../../components/ui";
import { dayShort, type Block } from "../../features/timetable/timetable";
import { useFormGuard } from "../../hooks/use-submission-guard";
import type { RoomScope, RoomSlot } from "../../generated/persistence";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";
import { useScheduleQuery } from "../../api/core-query";
import { workspaceActions } from "../../stores/workspace";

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
  const answer = useScheduleQuery({
    kind: "classRoom",
    key: block.key,
  }).value;
  // What the person changed; the rest follows Core's answer.
  const form = useForm<{ room?: string; scope?: RoomScope }>({
    initialValues: { room: undefined, scope: undefined },
  });
  const run = useFormGuard(form);
  const busy = form.submitting;
  const room = form.values.room ?? answer?.room ?? "";
  const scope = form.values.scope ?? answer?.scope ?? "once";
  const save = (room: string, scope: RoomScope) =>
    run(async () => {
      await workspaceActions.mutate({
        kind: "setClassRoom",
        key: block.key,
        room,
        scope,
      });
      close();
    });
  const school = answer?.schoolRoom;
  return (
    <Modal
      opened
      busy={busy}
      onClose={close}
      title={`${t("timetable.changeRoom")} · ${block.title}`}
      size="sm"
    >
      {answer && (
        <form
          aria-busy={busy}
          onSubmit={form.onSubmit(() => save(room, scope))}
        >
          <Stack>
            {answer.conflict && (
              <Text role="status">
                {t("courses.roomChangedBySchool", {
                  room: answer.conflict.room,
                  school: answer.conflict.schoolRoom,
                })}
              </Text>
            )}
            {!answer.conflict && (
              <>
                <TextInput
                  data-autofocus
                  label={t("common.room")}
                  {...form.getInputProps("room")}
                  value={room}
                  description={
                    school && (
                      // The school's room goes into the field.
                      <Anchor
                        component="button"
                        type="button"
                        onClick={() => form.setFieldValue("room", school)}
                      >
                        {t("exam.sourceValue", { value: school })}
                      </Anchor>
                    )
                  }
                />
                {answer.scopes.length > 1 && (
                  <SegmentedControl
                    aria-label={t("timetable.changeRoom")}
                    {...form.getInputProps("scope")}
                    value={scope}
                    data={answer.scopes.map((value) => ({
                      value,
                      label: scopeLabel(value, answer.slot),
                    }))}
                  />
                )}
              </>
            )}
            {answer.conflict ? (
              <FormActions
                error={form.errors.root}
                busy={busy}
                cancel={
                  <Button
                    variant="light"
                    disabled={busy}
                    onClick={() => void save(answer.room, "slot")}
                  >
                    {t("exam.keepMine")}
                  </Button>
                }
                submit={t("exam.usePublished")}
                submitProps={{
                  type: "button",
                  onClick: () => void save("", "slot"),
                }}
              />
            ) : (
              <FormActions
                error={form.errors.root}
                busy={busy}
                onCancel={close}
              />
            )}
          </Stack>
        </form>
      )}
    </Modal>
  );
}
