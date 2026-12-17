import { useState } from "react";
import {
  Button,
  Group,
  Modal,
  SegmentedControl,
  Stack,
  TextInput,
} from "../../components/ui";
import type { Block } from "../../components/timetable/timetable";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import type { ClassRoom } from "../../generated/persistence";
import { t } from "../../i18n";
import { useScheduleQuery } from "../../platform/core-query";
import { workspaceActions } from "../../store/workspace";

/** The room of one class, every week or this once, as Core's `ClassRoom` has
 * it. An empty room follows the school, or the weekly room. */
export function ClassRoomEditor({
  block,
  close,
}: {
  block: Block;
  close: () => void;
}) {
  const { busy, error, run } = useSubmissionGuard();
  const form = useScheduleQuery<ClassRoom>({
    kind: "classRoom",
    key: block.key,
  }).value;
  // What the person changed; the rest stays as the form opened.
  const [edit, setEdit] = useState<{ room?: string; once?: boolean }>({});
  const room = edit.room ?? form?.room ?? "";
  const once = edit.once ?? form?.once ?? false;
  const save = (room: string, everyWeek: boolean) =>
    void run(async () => {
      await workspaceActions.mutate({
        kind: "setClassRoom",
        key: block.key,
        room,
        everyWeek,
      });
      close();
    });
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
            save(room, !once);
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
                  autoFocus
                  label={t("common.room")}
                  value={room}
                  description={
                    form.schoolRoom
                      ? t("exam.sourceValue", { value: form.schoolRoom })
                      : undefined
                  }
                  onChange={(event) =>
                    setEdit({ ...edit, room: event.currentTarget.value })
                  }
                />
                {form.everyWeek && (
                  <SegmentedControl
                    aria-label={t("timetable.changeRoom")}
                    value={once ? "once" : "everyWeek"}
                    onChange={(value) =>
                      setEdit({ ...edit, once: value === "once" })
                    }
                    data={[
                      { value: "everyWeek", label: t("timetable.everyWeek") },
                      { value: "once", label: t("timetable.thisLessonOnly") },
                    ]}
                  />
                )}
              </>
            )}
            {error && (
              <p className="formError" role="alert">
                {error}
              </p>
            )}
            <Group justify="flex-end">
              {form.conflict ? (
                <>
                  <Button
                    variant="default"
                    disabled={busy}
                    onClick={() => save(form.room, true)}
                  >
                    {t("exam.keepMine")}
                  </Button>
                  <Button disabled={busy} onClick={() => save("", true)}>
                    {t("exam.usePublished")}
                  </Button>
                </>
              ) : (
                <>
                  <Button variant="default" disabled={busy} onClick={close}>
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
