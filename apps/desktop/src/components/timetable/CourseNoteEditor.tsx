import { useState, type ReactNode } from "react";
import { StickyNote } from "lucide-react";
import { Button, Group, Modal, Stack, TextInput } from "../ui";
import { useSubmissionGuard } from "../use-submission-guard";
import { t } from "../../i18n";
import { workspaceActions } from "../../store/workspace";
import type { Block, BlockAction } from "./timetable";

/** The right-click entry for a class's note, and the form it opens; every
 * timetable that can be edited offers both. */
export function useCourseNote(): {
  noteActions: (block: Block) => BlockAction[];
  noteEditor: ReactNode;
} {
  const [noteOf, setNoteOf] = useState<Block>();
  return {
    // The note is the course's own; a weekly event has none.
    noteActions: (block) =>
      block.kind === "event"
        ? []
        : [
            {
              label: t(block.note ? "timetable.editNote" : "timetable.addNote"),
              icon: StickyNote,
              run: () => setNoteOf(block),
            },
          ],
    noteEditor: noteOf && (
      <CourseNoteEditor
        key={noteOf.key}
        block={noteOf}
        close={() => setNoteOf(undefined)}
      />
    ),
  };
}

function CourseNoteEditor({
  block,
  close,
}: {
  block: Block;
  close: () => void;
}) {
  const { busy, error, run } = useSubmissionGuard();
  const [note, setNote] = useState(block.note ?? "");
  const save = () =>
    void run(async () => {
      await workspaceActions.mutate({
        kind: "setTimetableNote",
        courseId: block.courseId ?? block.id,
        note,
      });
      close();
    });
  return (
    <Modal
      opened
      onClose={() => !busy && close()}
      closeOnClickOutside={!busy}
      closeOnEscape={!busy}
      title={`${t("timetable.note")} · ${block.title}`}
      size="sm"
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <Stack aria-busy={busy}>
          <TextInput
            data-autofocus
            label={t("timetable.note")}
            description={t("timetable.noteHint")}
            value={note}
            onChange={(event) => setNote(event.currentTarget.value)}
          />
          {error && (
            <p className="formError" role="alert">
              {error}
            </p>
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
    </Modal>
  );
}
